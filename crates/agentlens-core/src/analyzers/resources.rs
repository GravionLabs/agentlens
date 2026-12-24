//! What the sessions used in memory and CPU, from their resource samples.
//!
//! A peak is the largest sampled value. A group or command without samples has no value (`None`),
//! never 0. PSS and RSS values are compared as they are, and a row that holds both says `mixed`.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::analyzers::cost::{self, Grouping};
use crate::model::{CpuTime, MemoryKind, ResourceSample, SessionEvents, Source};

/// How many commands a shell lists when its user names no number.
pub const DEFAULT_TOP: usize = 10;

/// What a reader of the report has to know about its values.
const NOTES: [&str; 3] = [
    "A peak is the largest sampled value; the real peak can lie between two samples.",
    "CPU time is estimated from the CPU load and the sample interval.",
    "Commands come from the largest processes of each sample only, so their CPU time and sessions \
     are lower bounds; the peak of a command is that of its largest single process.",
];

/// How the memory of the values behind one peak was counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PeakKind {
    Pss,
    Rss,
    /// Both kinds: the peak is the largest of values that are not counted alike.
    Mixed,
}

impl PeakKind {
    /// The name in JSON and CSV.
    pub fn id(self) -> &'static str {
        match self {
            PeakKind::Pss => "pss",
            PeakKind::Rss => "rss",
            PeakKind::Mixed => "mixed",
        }
    }
}

impl From<MemoryKind> for PeakKind {
    fn from(kind: MemoryKind) -> Self {
        match kind {
            MemoryKind::Pss => PeakKind::Pss,
            MemoryKind::Rss => PeakKind::Rss,
        }
    }
}

/// The largest sampled memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeakMemory {
    pub bytes: u64,
    pub kind: PeakKind,
    /// Whether every sample behind the peak named its session: a peak that includes a sample tied
    /// by directory and time is estimated (ADR 0012).
    pub measured: bool,
}

impl PeakMemory {
    fn add(peak: &mut Option<PeakMemory>, bytes: u64, kind: MemoryKind, measured: bool) {
        let new = PeakMemory {
            bytes,
            kind: kind.into(),
            measured,
        };
        let Some(old) = peak else {
            *peak = Some(new);
            return;
        };
        if old.kind != new.kind {
            old.kind = PeakKind::Mixed;
        }
        old.bytes = old.bytes.max(bytes);
        old.measured &= measured;
    }
}

/// The samples behind a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SampleRange {
    pub count: u64,
    /// The time of the first and of the last sample.
    pub from: Timestamp,
    pub to: Timestamp,
    /// Whether every sample named its session.
    pub measured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceRow {
    pub key: String,
    /// Sessions of the group, with and without samples.
    pub sessions: u64,
    pub sessions_with_data: u64,
    /// `None`, like `cpu_time` and `samples`, when no session of the group has samples.
    pub peak_memory: Option<PeakMemory>,
    /// Summed over all samples of the group.
    pub cpu_time: Option<CpuTime>,
    pub samples: Option<SampleRange>,
}

/// The use of one program over all selected sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandRow {
    /// The program only, never its arguments.
    pub command: String,
    pub peak_memory: PeakMemory,
    pub cpu_time: CpuTime,
    /// The sessions it ran in.
    pub sessions: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceReport {
    /// Sorted by peak memory, largest first, then by key; rows without data last.
    pub rows: Vec<ResourceRow>,
    /// The commands with the highest peak memory, largest first, then by name.
    pub commands: Vec<CommandRow>,
    /// Sessions of the selection.
    pub sessions: u64,
    pub sessions_with_data: u64,
    pub sessions_without_data: u64,
    pub notes: Vec<String>,
}

/// Adds CPU time; the sum is measured only if every part is.
fn add_cpu(sum: &mut Option<CpuTime>, more: CpuTime) {
    let sum = sum.get_or_insert(CpuTime {
        millis: 0,
        measured: true,
    });
    sum.millis = sum.millis.saturating_add(more.millis);
    sum.measured &= more.measured;
}

#[derive(Default)]
struct Command<'a> {
    peak: Option<PeakMemory>,
    cpu: Option<CpuTime>,
    sessions: HashSet<(Source, &'a str)>,
}

/// How many commands the command line and the MCP server list when not told otherwise.
pub const DEFAULT_TOP: usize = 25;

/// Groups the samples of `sessions` by `group` and lists the `top` commands (0 lists all). Samples
/// of other sessions are left out. A grouping by model has no meaning here and yields no rows.
pub fn analyze(
    sessions: &[SessionEvents],
    samples: &[ResourceSample],
    group: Grouping,
    top: usize,
) -> ResourceReport {
    let mut of_session: HashMap<(Source, &str), Vec<&ResourceSample>> = HashMap::new();
    for s in samples {
        of_session
            .entry((s.source, s.session_id.as_str()))
            .or_default()
            .push(s);
    }
    let mut report = ResourceReport {
        notes: NOTES.map(str::to_owned).to_vec(),
        ..ResourceReport::default()
    };
    let mut rows: BTreeMap<String, ResourceRow> = BTreeMap::new();
    let mut commands: BTreeMap<&str, Command> = BTreeMap::new();
    let mut seen: HashSet<(Source, &str)> = HashSet::new();
    for se in sessions {
        let id = (se.session.source, se.session.id.as_str());
        // A session listed twice must not count its samples twice.
        if !seen.insert(id) {
            continue;
        }
        report.sessions += 1;
        let own = of_session.get(&id).map(Vec::as_slice).unwrap_or_default();
        report.sessions_with_data += u64::from(!own.is_empty());
        let Some(key) = cost::group_key(se, group) else {
            continue;
        };
        let row = rows.entry(key.clone()).or_insert_with(|| ResourceRow {
            key,
            sessions: 0,
            sessions_with_data: 0,
            peak_memory: None,
            cpu_time: None,
            samples: None,
        });
        row.sessions += 1;
        row.sessions_with_data += u64::from(!own.is_empty());
        for s in own {
            let named = s.measured;
            PeakMemory::add(&mut row.peak_memory, s.memory_bytes, s.memory_kind, named);
            add_cpu(&mut row.cpu_time, s.cpu_time);
            let range = row.samples.get_or_insert(SampleRange {
                count: 0,
                from: s.at,
                to: s.at,
                measured: true,
            });
            range.count += 1;
            range.from = range.from.min(s.at);
            range.to = range.to.max(s.at);
            range.measured &= named;
            for p in &s.processes {
                let command = commands.entry(p.program.as_str()).or_default();
                PeakMemory::add(&mut command.peak, p.memory_bytes, p.memory_kind, named);
                add_cpu(&mut command.cpu, p.cpu_time);
                command.sessions.insert(id);
            }
        }
    }
    report.sessions_without_data = report.sessions - report.sessions_with_data;
    // Both sorts are stable over the order by name of the maps; `None` sorts last.
    report.rows = rows.into_values().collect();
    report
        .rows
        .sort_by_key(|r| std::cmp::Reverse(r.peak_memory.map(|p| p.bytes)));
    report.commands = commands
        .into_iter()
        .filter_map(|(name, c)| {
            Some(CommandRow {
                command: name.to_owned(),
                peak_memory: c.peak?,
                cpu_time: c.cpu?,
                sessions: c.sessions.len() as u64,
            })
        })
        .collect();
    report
        .commands
        .sort_by_key(|c| std::cmp::Reverse(c.peak_memory.bytes));
    if top > 0 {
        report.commands.truncate(top);
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ResourceProcess, SampleTie, Session};

    fn session(id: &str, project: &str) -> SessionEvents {
        let mut s = Session::new(id, Source::ClaudeCode);
        s.project_dir = Some(project.into());
        SessionEvents::new(s)
    }

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    fn cpu(millis: u64) -> CpuTime {
        CpuTime {
            millis,
            measured: false,
        }
    }

    fn sample(session: &str, second: i64, bytes: u64, kind: MemoryKind) -> ResourceSample {
        ResourceSample {
            at: at(second),
            source: Source::ClaudeCode,
            session_id: session.into(),
            tie: SampleTie::SessionId,
            memory_bytes: bytes,
            memory_kind: kind,
            cpu_percent: 10.0,
            measured: true,
            cpu_time: cpu(1000),
            processes: Vec::new(),
        }
    }

    fn process(program: &str, bytes: u64, kind: MemoryKind, millis: u64) -> ResourceProcess {
        ResourceProcess {
            program: program.into(),
            memory_bytes: bytes,
            memory_kind: kind,
            cpu_percent: 10.0,
            cpu_time: cpu(millis),
        }
    }

    fn by_project(sessions: &[SessionEvents], samples: &[ResourceSample]) -> ResourceReport {
        analyze(sessions, samples, Grouping::Project, 10)
    }

    #[test]
    fn a_project_has_the_larger_peak_and_the_summed_cpu_time_of_its_sessions() {
        let sessions = [session("a", "/work/demo"), session("b", "/work/demo")];
        let samples = [
            sample("a", 20, 500, MemoryKind::Pss),
            sample("b", 10, 900, MemoryKind::Pss),
            sample("b", 30, 100, MemoryKind::Pss),
        ];

        let report = by_project(&sessions, &samples);

        assert_eq!(
            report.rows,
            [ResourceRow {
                key: "/work/demo".into(),
                sessions: 2,
                sessions_with_data: 2,
                peak_memory: Some(PeakMemory {
                    bytes: 900,
                    kind: PeakKind::Pss,
                    measured: true
                }),
                cpu_time: Some(cpu(3000)),
                samples: Some(SampleRange {
                    count: 3,
                    from: at(10),
                    to: at(30),
                    measured: true
                }),
            }]
        );
        assert!(report.notes[0].contains("between two samples"));
    }

    #[test]
    fn a_session_without_samples_has_no_numbers_and_is_counted() {
        let sessions = [session("a", "/work/demo"), session("none", "/work/other")];
        let samples = [
            sample("a", 1, 500, MemoryKind::Rss),
            sample("not-selected", 1, 9000, MemoryKind::Rss),
        ];

        let report = by_project(&sessions, &samples);

        assert_eq!(
            (
                report.sessions,
                report.sessions_with_data,
                report.sessions_without_data
            ),
            (2, 1, 1)
        );
        assert_eq!(report.rows[0].peak_memory.map(|p| p.bytes), Some(500));
        let empty = &report.rows[1];
        assert_eq!(empty.key, "/work/other");
        assert_eq!((empty.sessions, empty.sessions_with_data), (1, 0));
        assert_eq!(empty.peak_memory, None);
        assert_eq!(empty.cpu_time, None);
        assert_eq!(empty.samples, None);
        let json = serde_json::to_value(empty).unwrap();
        assert!(json["peak_memory"].is_null() && json["cpu_time"].is_null());
    }

    #[test]
    fn a_session_listed_twice_counts_once() {
        let sessions = [session("a", "/work/demo"), session("a", "/work/demo")];
        let report = by_project(&sessions, &[sample("a", 1, 5, MemoryKind::Rss)]);
        assert_eq!(report.sessions, 1);
        assert_eq!(report.rows[0].cpu_time, Some(cpu(1000)));
    }

    #[test]
    fn commands_are_ordered_by_peak_memory_then_name_and_cut_to_the_top() {
        let sessions = [session("a", "/work/demo"), session("b", "/work/demo")];
        let mut first = sample("a", 1, 100, MemoryKind::Pss);
        first.processes = vec![
            process("zeta", 300, MemoryKind::Pss, 10),
            process("alpha", 300, MemoryKind::Pss, 20),
            process("small", 1, MemoryKind::Pss, 30),
        ];
        let mut second = sample("b", 2, 100, MemoryKind::Pss);
        second.processes = vec![
            process("big", 700, MemoryKind::Pss, 40),
            process("zeta", 200, MemoryKind::Rss, 50),
        ];

        let report = analyze(&sessions, &[first, second], Grouping::Project, 3);

        let names: Vec<&str> = report.commands.iter().map(|c| c.command.as_str()).collect();
        assert_eq!(names, ["big", "alpha", "zeta"]);
        let zeta = &report.commands[2];
        assert_eq!(
            zeta.peak_memory,
            PeakMemory {
                bytes: 300,
                kind: PeakKind::Mixed,
                measured: true
            }
        );
        assert_eq!((zeta.cpu_time, zeta.sessions), (cpu(60), 2));
        assert_eq!(report.commands[0].peak_memory.kind, PeakKind::Pss);
    }

    #[test]
    fn a_top_of_zero_lists_every_command() {
        let sessions = [session("a", "/work/demo")];
        let mut s = sample("a", 1, 100, MemoryKind::Pss);
        s.processes = vec![
            process("one", 2, MemoryKind::Pss, 1),
            process("two", 1, MemoryKind::Pss, 1),
        ];
        let report = analyze(&sessions, &[s], Grouping::Project, 0);
        assert_eq!(report.commands.len(), 2);
    }

    #[test]
    fn a_row_with_pss_and_rss_samples_says_mixed() {
        let sessions = [session("a", "/work/demo")];
        let samples = [
            sample("a", 1, 500, MemoryKind::Rss),
            sample("a", 2, 400, MemoryKind::Pss),
            sample("a", 3, 300, MemoryKind::Pss),
        ];
        let report = by_project(&sessions, &samples);
        let peak = report.rows[0].peak_memory.unwrap();
        assert_eq!((peak.bytes, peak.kind), (500, PeakKind::Mixed));
    }

    #[test]
    fn an_estimated_sample_marks_every_value_that_includes_it() {
        let sessions = [session("a", "/work/demo")];
        // Smaller than the measured one: the peak still includes it.
        let mut guessed = sample("a", 2, 100, MemoryKind::Rss);
        guessed.measured = false;
        guessed.processes = vec![process("demo", 1, MemoryKind::Rss, 1)];
        let mut named = sample("a", 1, 500, MemoryKind::Rss);
        named.processes = vec![process("demo", 9, MemoryKind::Rss, 1)];
        let report = by_project(&sessions, &[named, guessed]);
        let row = &report.rows[0];
        assert!(!row.peak_memory.unwrap().measured);
        assert!(!row.samples.unwrap().measured);
        assert!(!row.cpu_time.unwrap().measured);
        assert!(!report.commands[0].peak_memory.measured);
    }

    #[test]
    fn rows_group_by_session_branch_and_issue() {
        let mut a = session("a", "/work/demo");
        a.session.branch = Some("feat/12-demo".into());
        let sessions = [a, session("b", "/work/demo")];
        let samples = [sample("b", 1, 5, MemoryKind::Rss)];
        let keys = |group| -> Vec<String> {
            analyze(&sessions, &samples, group, 1)
                .rows
                .into_iter()
                .map(|r| r.key)
                .collect()
        };
        assert_eq!(keys(Grouping::Session), ["b", "a"]);
        assert_eq!(keys(Grouping::Branch), [cost::NO_BRANCH, "feat/12-demo"]);
        assert_eq!(keys(Grouping::Issue), [cost::UNASSIGNED, "#12"]);
    }
}
