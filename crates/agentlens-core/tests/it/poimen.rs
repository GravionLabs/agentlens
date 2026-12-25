use std::path::PathBuf;

use crate::support::TempHome;
use agentlens_core::adapters::poimen::{ResourceSamples, read_samples};
use agentlens_core::env::Env;
use agentlens_core::model::{MemoryKind, SampleTie, Session, Source};
use jiff::Timestamp;

/// 2026-12-01T10:00:00Z, the start of every session here.
const START_MS: i64 = 1_796_119_200_000;

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_millisecond(START_MS + seconds * 1000).unwrap()
}

/// A session of one hour in `dir`.
fn session(id: &str, source: Source, dir: &str) -> Session {
    let mut s = Session::new(id, source);
    s.project_dir = Some(PathBuf::from(dir));
    s.started_at = Some(at(0));
    s.ended_at = Some(at(3600));
    s
}

fn two_sessions() -> Vec<Session> {
    vec![
        session("sess-a", Source::ClaudeCode, "/work/demo"),
        session("sess-b", Source::CopilotCli, "/work/other"),
    ]
}

/// The environment of `home` with the state directory at `home/state`.
fn env(home: &TempHome) -> Env {
    home.env().with_var(
        "POIMEN_STATE_DIR",
        home.path().join("state").to_string_lossy(),
    )
}

/// One line of the file; `extra` is added to the object (`"agent":"claude",`).
fn line(seconds: i64, terminal: &str, extra: &str) -> String {
    let at_ms = START_MS + seconds * 1000;
    format!(
        "{{\"v\":1,\"at_ms\":{at_ms},\"terminal_id\":\"{terminal}\",{extra}\
         \"memory_bytes\":1000,\"memory_kind\":\"rss\",\"cpu_percent\":20}}\n"
    )
}

fn read(lines: &str, sessions: &[Session]) -> ResourceSamples {
    let home = TempHome::new();
    home.write("state/resources.jsonl", lines);
    read_samples(&env(&home), sessions)
}

fn ids(read: &ResourceSamples) -> Vec<&str> {
    read.samples.iter().map(|s| s.session_id.as_str()).collect()
}

#[test]
fn samples_of_two_sessions_come_per_session_with_memory_kind_and_cpu_time() {
    let home = TempHome::new();
    let file = home.copy_fixture("poimen/resources.jsonl", "state/resources.jsonl");
    let before = std::fs::read(&file).unwrap();

    let read = read_samples(&env(&home), &two_sessions());

    assert_eq!(read.warnings, []);
    let by_session = read.by_session();
    assert_eq!(by_session.len(), 2);
    let a = &by_session[&(Source::ClaudeCode, "sess-a")];
    assert_eq!(a.len(), 2);
    assert_eq!((a[0].at, a[1].at), (at(10), at(20)));
    assert_eq!(
        (a[0].memory_bytes, a[0].memory_kind, a[0].cpu_percent),
        (524_288_000, MemoryKind::Pss, 150.0)
    );
    assert_eq!(a[0].tie, SampleTie::SessionId);
    assert!(a[0].measured);
    // 150 % of one core over 10 s, derived and so estimated.
    assert_eq!(a[0].cpu_time.millis, 15_000);
    assert!(!a[0].cpu_time.measured);
    let b = &by_session[&(Source::CopilotCli, "sess-b")];
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].memory_kind, MemoryKind::Rss);
    assert_eq!(b[0].cpu_time.millis, 2_500);
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn a_command_line_keeps_only_the_program() {
    let home = TempHome::new();
    home.copy_fixture("poimen/resources.jsonl", "state/resources.jsonl");

    let read = read_samples(&env(&home), &two_sessions());

    let programs: Vec<&str> = read.samples[0]
        .processes
        .iter()
        .map(|p| p.program.as_str())
        .collect();
    assert_eq!(programs, ["cargo", "node"]);
    // Each process has its own CPU time, from its own load and as estimated as the sample's.
    for p in &read.samples[0].processes {
        assert_eq!(p.cpu_time.millis, (p.cpu_percent * 100.0).round() as u64);
        assert!(!p.cpu_time.measured);
    }
    let all = format!("{:?}", read.samples);
    for left_out in ["--release", "not-a-secret", "server.js", "/opt/demo"] {
        assert!(!all.contains(left_out), "{left_out} was kept");
    }
}

#[test]
fn a_missing_file_is_no_data_and_no_warning() {
    let home = TempHome::new();
    assert_eq!(
        read_samples(&env(&home), &two_sessions()),
        ResourceSamples::default()
    );
    assert_eq!(
        read_samples(&home.env(), &two_sessions()),
        ResourceSamples::default()
    );
}

#[test]
fn an_unknown_version_and_a_malformed_line_warn_and_the_rest_is_read() {
    let home = TempHome::new();
    let file = home.copy_fixture("poimen/broken.jsonl", "state/resources.jsonl");

    let read = read_samples(&env(&home), &two_sessions());

    // The unfinished last line is skipped without a warning.
    assert_eq!(read.samples.len(), 2);
    assert_eq!(read.samples[1].at, at(30));
    let warnings: Vec<(&str, &str)> = read
        .warnings
        .iter()
        .map(|w| (w.message.as_str(), w.location.as_deref().unwrap()))
        .collect();
    let location = |line| format!("{}:{line}", file.display());
    assert_eq!(
        warnings,
        [
            (
                "malformed resource sample; 1 line(s) skipped",
                location(2).as_str()
            ),
            (
                "unknown format version of the resource samples; 1 line(s) skipped",
                location(3).as_str()
            ),
        ]
    );
}

#[test]
fn a_sample_outside_every_session_is_counted_and_not_guessed() {
    let claude = "\"agent\":\"claude\",";
    let lines = [
        // A session id that is not known, although directory and time would fit.
        line(1, "t1", "\"session_id\":\"gone\",\"cwd\":\"/work/demo\","),
        // The id of another client's session.
        line(2, "t1", &format!("{claude}\"session_id\":\"sess-b\",")),
        // No session id: another directory, another client, after the end.
        line(3, "t1", "\"cwd\":\"/work/elsewhere\","),
        line(4, "t1", "\"agent\":\"aider\",\"cwd\":\"/work/demo\","),
        line(3601, "t1", "\"cwd\":\"/work/demo\","),
    ]
    .concat();

    let read = read(&lines, &two_sessions());

    assert_eq!(read.samples, []);
    assert_eq!(read.warnings.len(), 1);
    assert_eq!(
        read.warnings[0].message,
        "5 resource sample(s) fit no single session; skipped"
    );
}

#[test]
fn without_a_session_id_directory_and_time_tie_an_estimated_sample() {
    let mut in_worktree = session("sess-w", Source::ClaudeCode, "/work/demo");
    in_worktree.worktree_dir = Some(PathBuf::from("/work/demo/.worktrees/one"));
    let lines = [
        line(0, "t1", "\"cwd\":\"/work/demo/.worktrees/one\","),
        line(
            3600,
            "t1",
            "\"agent\":\"claude\",\"cwd\":\"/work/demo/.worktrees/one\",",
        ),
    ]
    .concat();

    let read = read(&lines, &[in_worktree]);

    assert_eq!(ids(&read), ["sess-w", "sess-w"]);
    assert!(
        read.samples
            .iter()
            .all(|s| s.tie == SampleTie::DirectoryAndTime && !s.measured)
    );
}

#[test]
fn two_sessions_that_fit_leave_the_sample_unassigned_unless_the_agent_tells_them_apart() {
    let sessions = [
        session("sess-a", Source::ClaudeCode, "/work/demo"),
        session("sess-c", Source::CopilotCli, "/work/demo"),
    ];
    let lines = [
        line(1, "t1", "\"cwd\":\"/work/demo\","),
        line(2, "t1", "\"agent\":\"copilot\",\"cwd\":\"/work/demo\","),
    ]
    .concat();

    let read = read(&lines, &sessions);

    assert_eq!(ids(&read), ["sess-c"]);
    assert_eq!(read.warnings.len(), 1);
}

#[test]
fn a_session_without_an_end_is_not_matched_by_time() {
    let mut open = session("sess-a", Source::ClaudeCode, "/work/demo");
    open.ended_at = None;
    let read = read(&line(1, "t1", "\"cwd\":\"/work/demo\","), &[open]);
    assert_eq!(read.samples, []);
}

#[test]
fn the_older_file_is_read_too_and_a_line_in_both_counts_once() {
    let id = "\"session_id\":\"sess-a\",";
    let (first, second, third) = (line(1, "t1", id), line(2, "t1", id), line(3, "t1", id));
    let home = TempHome::new();
    home.write("state/resources.1.jsonl", format!("{first}{second}"));
    home.write("state/resources.jsonl", format!("{second}{third}"));

    let read = read_samples(&env(&home), &two_sessions());

    let times: Vec<Timestamp> = read.samples.iter().map(|s| s.at).collect();
    assert_eq!(times, [at(1), at(2), at(3)]);
    assert_eq!(read.warnings, []);
}

#[test]
fn both_channels_are_read_from_the_default_directories() {
    let (stable, rc) = if cfg!(windows) {
        (
            "AppData/Local/poimen-server",
            "AppData/Local/poimen-server-rc",
        )
    } else {
        (".local/state/poimen", ".local/state/poimen-rc")
    };
    let id = "\"session_id\":\"sess-a\",";
    let home = TempHome::new();
    // Each server counts its terminals itself, so the same id and time are two samples.
    home.write(&format!("{stable}/resources.jsonl"), line(1, "t1", id));
    home.write(&format!("{rc}/resources.jsonl"), line(1, "t1", id));

    let read = read_samples(&home.env(), &two_sessions());

    assert_eq!(read.samples.len(), 2);
}

#[test]
fn a_file_that_cannot_be_read_warns_and_the_other_is_read() {
    let home = TempHome::new();
    // A directory where the older file is expected.
    std::fs::create_dir_all(home.path().join("state/resources.1.jsonl")).unwrap();
    home.write(
        "state/resources.jsonl",
        line(1, "t1", "\"session_id\":\"sess-a\","),
    );

    let read = read_samples(&env(&home), &two_sessions());

    assert_eq!(ids(&read), ["sess-a"]);
    assert_eq!(read.warnings.len(), 1);
}
