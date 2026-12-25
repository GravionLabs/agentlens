//! Resource samples of poimen: `resources.jsonl` and the older `resources.1.jsonl` in the state
//! directory of the poimen server, one JSON object per terminal and sample. The format is documented
//! in the protocol of poimen-server, "Resource samples file"; ADR 0012 says what AgentLens takes from
//! it and how a sample is tied to a session.
//!
//! The files yield no sessions, so this is not an [`crate::adapter::Adapter`]: [`read_samples`] ties
//! the samples to the sessions the adapters read. The files are never written to, and neither the
//! working directory of a line nor the arguments of a process are kept.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::Deserialize;

use crate::env::Env;
use crate::model::{
    CpuTime, MemoryKind, ResourceProcess, ResourceSample, SampleTie, Session, Source, Warning,
};

/// The older file first: this is the order the lines were written in.
const FILES: [&str; 2] = ["resources.1.jsonl", "resources.jsonl"];
/// The only format version this reader knows.
const VERSION: u64 = 1;
/// The documented sample interval of poimen; a line does not carry it.
const INTERVAL_MS: f64 = 10_000.0;

/// The samples that could be tied to a session, and what was skipped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResourceSamples {
    /// Ordered by time.
    pub samples: Vec<ResourceSample>,
    pub warnings: Vec<Warning>,
}

impl ResourceSamples {
    /// The samples of each session, each list ordered by time.
    pub fn by_session(&self) -> BTreeMap<(Source, &str), Vec<&ResourceSample>> {
        let mut out: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for s in &self.samples {
            out.entry((s.source, s.session_id.as_str()))
                .or_default()
                .push(s);
        }
        out
    }
}

/// The state directories to read: `$POIMEN_STATE_DIR` alone, else those of the stable and the rc
/// channel of poimen.
fn state_dirs(env: &Env, windows: bool) -> Vec<PathBuf> {
    if let Some(dir) = env.var("POIMEN_STATE_DIR") {
        return vec![PathBuf::from(dir)];
    }
    let (base, names) = if windows {
        let base = env
            .var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| env.home().join("AppData").join("Local"));
        (base, ["poimen-server", "poimen-server-rc"])
    } else {
        let base = env
            .var("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| env.home().join(".local").join("state"));
        (base, ["poimen", "poimen-rc"])
    };
    names.iter().map(|n| base.join(n)).collect()
}

#[derive(Deserialize)]
struct Line {
    at_ms: i64,
    terminal_id: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    agent: Option<String>,
    #[serde(default)]
    session_id: Option<String>,
    memory_bytes: u64,
    memory_kind: MemoryKind,
    cpu_percent: f64,
    #[serde(default)]
    processes: Vec<LineProcess>,
}

#[derive(Deserialize)]
struct LineProcess {
    command: String,
    memory_bytes: u64,
    memory_kind: MemoryKind,
    cpu_percent: f64,
}

enum Bad {
    Malformed,
    Version,
}

/// The version is looked at first: a line of another version may have another shape.
fn parse(line: &[u8]) -> Result<(Timestamp, Line), Bad> {
    let value: serde_json::Value = serde_json::from_slice(line).map_err(|_| Bad::Malformed)?;
    match value.get("v").and_then(serde_json::Value::as_u64) {
        Some(VERSION) => {}
        Some(_) => return Err(Bad::Version),
        None => return Err(Bad::Malformed),
    }
    let line = Line::deserialize(value).map_err(|_| Bad::Malformed)?;
    let at = Timestamp::from_millisecond(line.at_ms).map_err(|_| Bad::Malformed)?;
    if line.cpu_percent < 0.0 {
        return Err(Bad::Malformed);
    }
    Ok((at, line))
}

/// The program of a command line: its first word without the directory, never an argument.
fn program(command: &str) -> Option<String> {
    let first = command.split_whitespace().next()?;
    let name = first.rsplit(['/', '\\']).next()?;
    (!name.is_empty()).then(|| name.to_owned())
}

/// The client that poimen's `agent` names (the name its hooks report, or the id of a source).
fn client(agent: &str) -> Option<Source> {
    match agent {
        "claude" => Some(Source::ClaudeCode),
        "copilot" => Some(Source::CopilotCli),
        _ => Source::from_id(agent),
    }
}

/// The sessions by the two things a sample can name them with.
struct Index<'a> {
    by_id: HashMap<&'a str, Vec<&'a Session>>,
    by_dir: HashMap<&'a Path, Vec<&'a Session>>,
}

impl<'a> Index<'a> {
    fn new(sessions: &'a [Session]) -> Self {
        let mut index = Index {
            by_id: HashMap::new(),
            by_dir: HashMap::new(),
        };
        for s in sessions {
            index.by_id.entry(s.id.as_str()).or_default().push(s);
            if let Some(dir) = s.worktree_dir.as_deref().or(s.project_dir.as_deref()) {
                index.by_dir.entry(dir).or_default().push(s);
            }
        }
        index
    }

    /// The one session a line belongs to, or `None` if no session or more than one fits.
    fn session_of(&self, line: &Line, at: Timestamp) -> Option<(&'a Session, SampleTie)> {
        let agent = line.agent.as_deref().filter(|a| !a.is_empty());
        let of_agent = |s: &Session| agent.is_none_or(|a| client(a) == Some(s.source));
        // A named session is never replaced by a guess, also when it is not found.
        if let Some(id) = line.session_id.as_deref().filter(|id| !id.is_empty()) {
            let found = only(self.by_id.get(id)?.iter().copied().filter(|s| of_agent(s)))?;
            return Some((found, SampleTie::SessionId));
        }
        let cwd = Path::new(line.cwd.as_deref().filter(|c| !c.is_empty())?);
        let found = only(self.by_dir.get(cwd)?.iter().copied().filter(|s| {
            of_agent(s)
                && s.started_at.is_some_and(|start| start <= at)
                && s.ended_at.is_some_and(|end| at <= end)
        }))?;
        Some((found, SampleTie::DirectoryAndTime))
    }
}

/// The one session of `candidates`; the same session listed twice counts once.
fn only<'a>(mut candidates: impl Iterator<Item = &'a Session>) -> Option<&'a Session> {
    let first = candidates.next()?;
    candidates
        .all(|s| s.source == first.source && s.id == first.id)
        .then_some(first)
}

/// CPU time of a load (percent of one core) over one sample interval; derived, so estimated.
fn cpu_time(cpu_percent: f64) -> CpuTime {
    CpuTime {
        // Saturates, so an absurd load cannot wrap.
        millis: (cpu_percent / 100.0 * INTERVAL_MS).round() as u64,
        measured: false,
    }
}

fn sample(at: Timestamp, line: Line, session: &Session, tie: SampleTie) -> ResourceSample {
    ResourceSample {
        at,
        source: session.source,
        session_id: session.id.clone(),
        tie,
        memory_bytes: line.memory_bytes,
        memory_kind: line.memory_kind,
        cpu_percent: line.cpu_percent,
        measured: tie == SampleTie::SessionId,
        cpu_time: cpu_time(line.cpu_percent),
        processes: line
            .processes
            .into_iter()
            .filter_map(|p| {
                Some(ResourceProcess {
                    program: program(&p.command)?,
                    memory_bytes: p.memory_bytes,
                    memory_kind: p.memory_kind,
                    cpu_percent: p.cpu_percent,
                    cpu_time: cpu_time(p.cpu_percent),
                })
            })
            .collect(),
    }
}

/// How many lines of one file were skipped for one reason, and the first of them.
#[derive(Default)]
struct Skipped {
    count: u64,
    first: u64,
}

impl Skipped {
    fn add(&mut self, number: u64) {
        if self.count == 0 {
            self.first = number;
        }
        self.count += 1;
    }

    /// Never quotes the line: it holds directories and session ids.
    fn warning(&self, what: &str, path: &Path) -> Option<Warning> {
        (self.count > 0).then(|| {
            Warning::new(format!("{what}; {} line(s) skipped", self.count)).at(format!(
                "{}:{}",
                path.display(),
                self.first
            ))
        })
    }
}

/// Calls `each` with every complete line of `file` and its number. A last line without a newline is
/// still being written and is left out.
fn complete_lines(file: File, mut each: impl FnMut(u64, &[u8])) -> io::Result<()> {
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    for number in 1.. {
        line.clear();
        reader.read_until(b'\n', &mut line)?;
        if line.pop() != Some(b'\n') {
            break;
        }
        each(number, &line);
    }
    Ok(())
}

/// Opens both files of a state directory before any of them is read, the current one first: poimen
/// moves a full file to `resources.1.jsonl`, and in this order a move between the two opens gives
/// the same lines twice (dropped by the caller) instead of losing them.
fn open_files(dir: &Path, warnings: &mut Vec<Warning>) -> Vec<(PathBuf, File)> {
    let mut open: Vec<(PathBuf, File)> = FILES
        .iter()
        .rev()
        .filter_map(|name| {
            let path = dir.join(name);
            match File::open(&path) {
                Ok(file) => Some((path, file)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => {
                    warnings.push(Warning::new(e.to_string()).at(path.display().to_string()));
                    None
                }
            }
        })
        .collect();
    open.reverse();
    open
}

/// Reads the samples of poimen and ties each to one of `sessions`.
///
/// Pass every session that was read, not a selection: a sample of a session that is not in
/// `sessions` is counted as fitting none. No file means no samples and no warning. A line that
/// cannot be read and a sample that fits no session are skipped with a warning.
pub fn read_samples(env: &Env, sessions: &[Session]) -> ResourceSamples {
    let index = Index::new(sessions);
    let mut out = ResourceSamples::default();
    let mut unassigned = 0u64;
    for dir in state_dirs(env, cfg!(windows)) {
        // A terminal has one sample per instant; see `open_files`.
        let mut seen: HashSet<(String, i64)> = HashSet::new();
        for (path, file) in open_files(&dir, &mut out.warnings) {
            let mut malformed = Skipped::default();
            let mut version = Skipped::default();
            let read = complete_lines(file, |number, bytes| {
                if bytes.trim_ascii().is_empty() {
                    return;
                }
                match parse(bytes) {
                    Err(Bad::Malformed) => malformed.add(number),
                    Err(Bad::Version) => version.add(number),
                    Ok((at, line)) => {
                        if !seen.insert((line.terminal_id.clone(), line.at_ms)) {
                            return;
                        }
                        match index.session_of(&line, at) {
                            Some((session, tie)) => {
                                out.samples.push(sample(at, line, session, tie));
                            }
                            None => unassigned += 1,
                        }
                    }
                }
            });
            if let Err(e) = read {
                out.warnings
                    .push(Warning::new(e.to_string()).at(path.display().to_string()));
            }
            out.warnings
                .extend(malformed.warning("malformed resource sample", &path));
            out.warnings
                .extend(version.warning("unknown format version of the resource samples", &path));
        }
    }
    if unassigned > 0 {
        out.warnings.push(Warning::new(format!(
            "{unassigned} resource sample(s) fit no single session; skipped"
        )));
    }
    out.samples.sort_by_key(|s| s.at);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_reads_both_channels_below_the_state_home() {
        let env = Env::for_home("/h");
        assert_eq!(
            state_dirs(&env, false),
            [
                Path::new("/h/.local/state/poimen"),
                Path::new("/h/.local/state/poimen-rc")
            ]
        );
        let env = env.with_var("XDG_STATE_HOME", "/s");
        assert_eq!(
            state_dirs(&env, false),
            [Path::new("/s/poimen"), Path::new("/s/poimen-rc")]
        );
    }

    #[test]
    fn windows_reads_both_channels_below_local_app_data() {
        let env = Env::for_home("/h").with_var("XDG_STATE_HOME", "/s");
        assert_eq!(
            state_dirs(&env, true),
            [
                Path::new("/h/AppData/Local/poimen-server"),
                Path::new("/h/AppData/Local/poimen-server-rc")
            ]
        );
        let env = env.with_var("LOCALAPPDATA", "/l");
        assert_eq!(
            state_dirs(&env, true),
            [
                Path::new("/l/poimen-server"),
                Path::new("/l/poimen-server-rc")
            ]
        );
    }

    #[test]
    fn the_state_dir_variable_is_the_only_directory() {
        let env = Env::for_home("/h").with_var("POIMEN_STATE_DIR", "/p");
        for windows in [false, true] {
            assert_eq!(state_dirs(&env, windows), [Path::new("/p")]);
        }
    }

    #[test]
    fn a_program_has_no_arguments_and_no_directory() {
        assert_eq!(program("cargo build --release").as_deref(), Some("cargo"));
        assert_eq!(program("/opt/demo/bin/node x.js").as_deref(), Some("node"));
        assert_eq!(program(r"C:\demo\git.exe log").as_deref(), Some("git.exe"));
        assert_eq!(program("  "), None);
        assert_eq!(program("/"), None);
    }
}
