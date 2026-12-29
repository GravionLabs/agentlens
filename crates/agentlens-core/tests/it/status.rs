//! `api::status_at`: the search for the session, further back step by step, and the choice by id.
//! The directories that count are tested on the binary of `agentlens-cli`.

use std::path::Path;

use crate::support::TempHome;
use agentlens_core::adapters::default_registry;
use agentlens_core::api::{self, Context, Filters};
use jiff::Timestamp;
use serde_json::json;

/// An absolute path; `/work/demo` is none on Windows.
const DEMO: &str = if cfg!(windows) {
    r"C:\work\demo"
} else {
    "/work/demo"
};
const NOW: &str = "2026-10-01T12:00:00Z";

/// An assistant line with one request in `DEMO`.
fn request(id: &str, at: &str) -> String {
    json!({"cwd": DEMO, "timestamp": at, "type": "assistant", "requestId": id,
        "message": {"id": id, "role": "assistant", "model": "made-up",
            "usage": {"input_tokens": 1, "output_tokens": 1}}})
    .to_string()
        + "\n"
}

fn claude(home: &TempHome, id: &str, at: &str) {
    home.write(
        &format!(".claude/projects/-work-demo/{id}.jsonl"),
        request(id, at),
    );
}

fn context(home: &TempHome) -> Context {
    Context {
        env: home.env(),
        registry: default_registry(),
    }
}

fn status(home: &TempHome, f: Filters) -> Result<Option<String>, String> {
    let now: Timestamp = NOW.parse().unwrap();
    api::status_at(&context(home), &f, Path::new(DEMO), now).map(|a| a.data.map(|s| s.id))
}

fn since(text: &str) -> Filters {
    Filters {
        since: Some(text.into()),
        ..Filters::default()
    }
}

fn by_id(id: &str) -> Filters {
    Filters {
        session: vec![id.into()],
        ..Filters::default()
    }
}

#[test]
fn a_session_of_the_last_day_is_found_and_an_older_one_only_with_since() {
    let home = TempHome::new();
    // Two days old, then twenty hours, then an hour.
    claude(&home, "days", "2026-09-29T12:00:00Z");
    assert_eq!(status(&home, Filters::default()), Ok(None));
    assert_eq!(status(&home, since("3d")), Ok(Some("days".into())));

    claude(&home, "hours", "2026-09-30T16:00:00Z");
    assert_eq!(status(&home, Filters::default()), Ok(Some("hours".into())));

    claude(&home, "recent", "2026-10-01T11:00:00Z");
    assert_eq!(status(&home, Filters::default()), Ok(Some("recent".into())));
    assert_eq!(status(&home, since("2026-10-01T11:30:00Z")), Ok(None));
}

#[test]
fn a_session_by_id_is_found_whatever_its_age() {
    let home = TempHome::new();
    claude(&home, "old", "2026-01-01T12:00:00Z");
    claude(&home, "new", "2026-10-01T11:00:00Z");
    assert_eq!(status(&home, by_id("old")), Ok(Some("old".into())));
    assert_eq!(status(&home, by_id("nope")), Ok(None));
    let two = Filters {
        session: vec!["old".into(), "new".into()],
        ..Filters::default()
    };
    assert!(status(&home, two).unwrap_err().contains("one session"));
}

#[test]
fn an_id_of_several_sources_is_an_error_unless_the_source_chooses() {
    let home = TempHome::new();
    claude(&home, "cp-1", "2026-10-01T11:00:00Z");
    home.copy_fixture(
        "copilot_cli/with_store.jsonl",
        ".copilot/session-state/cp-1/events.jsonl",
    );
    assert_eq!(
        status(&home, by_id("cp-1")),
        Err(
            "session `cp-1` is in several sources (claude-code, copilot-cli): choose one of them \
             as the source"
                .into()
        )
    );
    let chosen = Filters {
        sources: vec!["copilot-cli".into()],
        ..by_id("cp-1")
    };
    let now: Timestamp = NOW.parse().unwrap();
    let answer = api::status_at(&context(&home), &chosen, Path::new("/elsewhere"), now).unwrap();
    assert_eq!(answer.data.unwrap().source.id(), "copilot-cli");
}
