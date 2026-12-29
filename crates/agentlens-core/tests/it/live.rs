//! `api::live_at` reads the files at the moment of the call, past the cache of the registry.

use std::fs::OpenOptions;
use std::io::Write;
use std::time::Duration;

use crate::support::TempHome;
use agentlens_core::adapters::default_registry;
use agentlens_core::analyzers::live::LiveSession;
use agentlens_core::api::{self, Answer, Context, Filters};
use jiff::Timestamp;
use serde_json::json;

const NOW: &str = "2026-10-01T12:00:00Z";
const PRICES: &str = ".config/agentlens/prices.json";

fn now() -> Timestamp {
    NOW.parse().unwrap()
}

/// An assistant line with one request of `input` tokens.
fn request(cwd: &str, at: &str, id: &str, input: u64) -> String {
    json!({"cwd": cwd, "gitBranch": "feat/a", "timestamp": at, "type": "assistant", "requestId": id,
        "message": {"id": id, "role": "assistant", "model": "made-up",
            "usage": {"input_tokens": input, "output_tokens": 0,
                "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}}})
    .to_string()
        + "\n"
}

fn transcript(id: &str) -> String {
    format!(".claude/projects/-work-demo/{id}.jsonl")
}

fn append(home: &TempHome, rel: &str, text: &str) {
    let mut file = OpenOptions::new()
        .append(true)
        .open(home.path().join(rel))
        .unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

/// A context with the caching registry of the application.
fn cached(home: &TempHome) -> Context {
    Context {
        env: home.env(),
        registry: default_registry().with_cache(Duration::from_secs(300)),
    }
}

/// `a` started before the window and goes on in it; `b` runs in another project.
fn setup() -> (TempHome, Context) {
    let home = TempHome::new();
    home.write(
        &transcript("a"),
        [
            request("/work/a", "2026-10-01T09:00:00Z", "a1", 1_000_000),
            request("/work/a", "2026-10-01T11:58:00Z", "a2", 2_000_000),
        ]
        .concat(),
    );
    home.write(
        &transcript("b"),
        request("/work/b", "2026-10-01T11:59:00Z", "b1", 4_000_000),
    );
    home.write(PRICES, r#"{"made-up": {"input": 1, "output": 1}}"#);
    let ctx = cached(&home);
    (home, ctx)
}

fn live(ctx: &Context, f: &Filters) -> Answer<agentlens_core::analyzers::live::LiveReport> {
    api::live_at(ctx, f, 10, now()).unwrap()
}

fn ids(sessions: &[LiveSession]) -> Vec<&str> {
    sessions.iter().map(|s| s.id.as_str()).collect()
}

fn requests(ctx: &Context, f: &Filters) -> u64 {
    let answer = api::cost(ctx, f, "session", None, &[]).unwrap();
    answer.data.report.total.requests
}

#[test]
fn an_appended_event_is_in_the_next_answer_and_the_cache_stays_as_it_was() {
    let (home, ctx) = setup();
    // The period of the window as another analysis can ask for it: the same key of the cache.
    let window = Filters {
        since: Some("2026-10-01T11:50:00Z".into()),
        ..Filters::default()
    };
    let everything = Filters::default();
    assert_eq!(requests(&ctx, &everything), 3);
    assert_eq!(live(&ctx, &everything).data.sessions[1].requests, 2);

    append(
        &home,
        &transcript("a"),
        &request("/work/a", "2026-10-01T11:59:30Z", "a3", 8_000_000),
    );
    let after = live(&ctx, &everything).data.sessions;
    assert_eq!(ids(&after), ["a", "b"]);
    assert_eq!((after[0].requests, after[0].input), (3, 11_000_000));
    assert_eq!(after[0].context_tokens, Some(8_000_000));

    // What was cached before is still the answer, and the first live call left nothing behind.
    assert_eq!(requests(&ctx, &everything), 3);
    assert_eq!(requests(&ctx, &window), 3);
}

#[test]
fn the_cost_is_that_of_cost_by_session_without_a_period() {
    let (home, ctx) = setup();
    // A subagent, whose requests belong to the session.
    home.write(
        ".claude/projects/-work-demo/a/subagents/agent-x.jsonl",
        request("/work/a", "2026-10-01T11:58:30Z", "x1", 16_000_000),
    );
    let mut cost = api::cost(&ctx, &Filters::default(), "session", None, &[])
        .unwrap()
        .data
        .report
        .sessions;
    cost.sort_by(|x, y| x.session.cmp(&y.session));
    let mut found = live(&ctx, &Filters::default()).data.sessions;
    found.sort_by(|x, y| x.id.cmp(&y.id));
    assert_eq!(found[0].estimated_usd, 19.0);
    assert_eq!(found[0].context_tokens, Some(2_000_000));
    let of_cost: Vec<_> = cost
        .iter()
        .map(|s| (&s.session, s.requests, s.measured_usd, s.estimated_usd))
        .collect();
    let of_live: Vec<_> = found
        .iter()
        .map(|s| (&s.id, s.requests, s.measured_usd, s.estimated_usd))
        .collect();
    assert_eq!(of_live, of_cost);
}

#[test]
fn sources_project_and_session_apply_and_the_period_and_roles_do_not() {
    let (_home, ctx) = setup();
    let of = |f: Filters| {
        let answer = live(&ctx, &f);
        let ids: Vec<String> = answer.data.sessions.into_iter().map(|s| s.id).collect();
        ids
    };
    let all = Filters::default;
    assert_eq!(of(all()), ["b", "a"]);
    let f = Filters {
        project: Some("/work/a".into()),
        ..all()
    };
    assert_eq!(of(f), ["a"]);
    let f = Filters {
        session: vec!["b".into()],
        ..all()
    };
    assert_eq!(of(f), ["b"]);
    let f = Filters {
        sources: vec!["opencode".into()],
        ..all()
    };
    assert_eq!(of(f), [""; 0]);
    let f = Filters {
        since: Some("2027-01-01".into()),
        until: Some("2026-01-01".into()),
        roles: vec!["no-such-role".into()],
        ..all()
    };
    assert_eq!(of(f), ["b", "a"]);

    let unknown = Filters {
        sources: vec!["nope".into()],
        ..all()
    };
    assert!(api::live_at(&ctx, &unknown, 10, now()).is_err());
    for minutes in [0, 1_441] {
        assert!(api::live(&ctx, &all(), minutes).is_err(), "{minutes}");
    }
}

#[test]
fn a_transcript_not_modified_in_the_window_is_not_opened() {
    let (home, ctx) = setup();
    let old = home.write(&transcript("old"), "not json\n");
    let warnings = || live(&ctx, &Filters::default()).warnings;
    home.set_modified(&old, "2026-10-01T11:50:01Z");
    assert_eq!(warnings(), 1, "modified in the window: it is read");
    home.set_modified(&old, "2026-10-01T11:49:59Z");
    assert_eq!(warnings(), 0);
}

#[test]
fn a_half_written_last_line_gives_no_warning() {
    let (home, ctx) = setup();
    append(&home, &transcript("a"), r#"{"type":"assistant","mess"#);
    let copilot = ".copilot/session-state/cp/events.jsonl";
    home.write(
        copilot,
        concat!(
            r#"{"type":"user.message","data":{},"timestamp":"2026-10-01T11:57:00Z"}"#,
            "\n",
            r#"{"type":"user.mess"#
        ),
    );
    home.write(
        ".config/Code/User/workspaceStorage/ws/chatSessions/vs.jsonl",
        concat!(
            r#"{"kind":0,"v":{"sessionId":"vs","requests":[{"timestamp":1790855760000}]}}"#,
            "\n",
            r#"{"kind":1,"k":["requ"#
        ),
    );
    let answer = live(&ctx, &Filters::default());
    assert_eq!(ids(&answer.data.sessions), ["b", "a", "cp", "vs"]);
    assert_eq!((answer.warnings, answer.errors), (0, vec![]));
}

#[test]
fn a_broken_price_file_gives_the_sessions_and_an_error() {
    let (home, ctx) = setup();
    home.write(PRICES, "{ nope");
    let answer = live(&ctx, &Filters::default());
    assert_eq!(ids(&answer.data.sessions), ["b", "a"]);
    assert!(!answer.data.sessions[0].cost_known());
    assert_eq!(answer.errors.len(), 1);
    assert!(answer.errors[0].starts_with("cannot load prices: "));
}

#[test]
fn a_home_without_clients_has_no_live_session() {
    let home = TempHome::new();
    let answer = api::live(&cached(&home), &Filters::default(), 1_440).unwrap();
    assert_eq!(ids(&answer.data.sessions), [""; 0]);
}
