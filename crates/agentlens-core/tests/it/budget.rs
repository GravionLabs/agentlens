//! The budgets file, the sessions and the prices come together in `api::budget_at`.

use std::sync::{Arc, Mutex};

use crate::support::TempHome;
use agentlens_core::adapter::{Adapter, Detection, Registry, SessionFilter, SessionIter};
use agentlens_core::adapters::default_registry;
#[cfg(unix)]
use agentlens_core::analyzers::budget::{BudgetState, BudgetUse};
#[cfg(unix)]
use agentlens_core::api::Filters;
use agentlens_core::api::{self, Context};
use agentlens_core::env::Env;
use agentlens_core::model::Source;
use jiff::Timestamp;
use serde_json::json;

const BUDGETS: &str = ".config/agentlens/budgets.json";
const PRICES: &str = ".config/agentlens/prices.json";

fn ts(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// An assistant line with one request of `input` tokens in `cwd`.
fn request(session: &str, cwd: &str, at: &str, id: &str, input: u64) -> String {
    json!({"sessionId": session, "cwd": cwd, "timestamp": at, "type": "assistant",
        "isSidechain": false, "requestId": id,
        "message": {"id": id, "role": "assistant", "model": "made-up",
            "content": [{"type": "text", "text": "ok"}],
            "usage": {"input_tokens": input, "output_tokens": 0,
                "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}}})
    .to_string()
        + "\n"
}

/// `webshop` started on the day before 2026-10-02 (Zurich) and goes on into the day after it;
/// `other` ran on that day in another project. The model costs 1 USD per million tokens of input.
fn setup() -> (TempHome, Context) {
    let home = TempHome::new();
    let webshop = |at, id, input| request("webshop", "/work/webshop", at, id, input);
    home.write(
        ".claude/projects/-work-webshop/webshop.jsonl",
        [
            webshop("2026-10-01T21:59:59Z", "w1", 1_000_000),
            webshop("2026-10-01T22:00:00Z", "w2", 2_000_000),
            webshop("2026-10-02T21:59:59Z", "w3", 4_000_000),
            webshop("2026-10-02T22:00:00Z", "w4", 8_000_000),
        ]
        .concat(),
    );
    home.write(
        ".claude/projects/-work-other/other.jsonl",
        request(
            "other",
            "/work/other",
            "2026-10-02T08:00:00Z",
            "o1",
            16_000_000,
        ),
    );
    home.write(PRICES, r#"{"made-up": {"input": 1, "output": 1}}"#);
    let ctx = Context {
        env: home.env(),
        registry: default_registry(),
    };
    (home, ctx)
}

#[cfg(unix)]
fn budgets(ctx: &Context, now: &str) -> Vec<BudgetUse> {
    let answer = api::budget_at(ctx, Some("Europe/Zurich"), ts(now)).unwrap();
    assert_eq!(answer.errors, [""; 0]);
    answer.data.budgets
}

// `/work/webshop` is no absolute path on Windows.
#[cfg(unix)]
#[test]
fn the_cost_of_a_budget_is_the_total_of_cost_for_its_window() {
    let (home, ctx) = setup();
    home.write(
        BUDGETS,
        r#"{"budgets": [
            {"amount_usd": 200, "per": "month"},
            {"name": "webshop", "amount_usd": 10, "per": "day", "source": "claude-code",
             "project": "/work/webshop", "warn_at_percent": 60},
            {"amount_usd": 5, "per": "week", "source": "opencode"}
        ]}"#,
    );
    let uses = budgets(&ctx, "2026-10-02T10:00:00Z");
    let total: Vec<(&str, f64)> = uses
        .iter()
        .map(|b| (b.name.as_str(), b.estimated_usd))
        .collect();
    // The month starts at 2026-09-30T22:00:00Z; the day has `w2` and `w3` only.
    assert_eq!(
        total,
        [("month", 31.0), ("webshop", 6.0), ("week opencode", 0.0)]
    );
    assert_eq!(uses[1].since, ts("2026-10-01T22:00:00Z"));
    assert_eq!(uses[1].until, ts("2026-10-02T22:00:00Z"));
    assert_eq!(uses[1].state, BudgetState::Warning);

    for b in &uses {
        let filters = Filters {
            since: Some(b.since.to_string()),
            until: Some(b.until.to_string()),
            tz: Some("Europe/Zurich".into()),
            sources: b.source.iter().map(|s| s.id().to_owned()).collect(),
            project: b.project.clone(),
            ..Filters::default()
        };
        let cost = api::cost(&ctx, &filters, "model", None, &[]).unwrap();
        let cost = cost.data.report.total;
        assert_eq!(
            (b.requests, b.measured_usd, b.estimated_usd),
            (cost.requests, cost.measured_usd, cost.estimated_usd),
            "{}",
            b.name
        );
    }
}

#[test]
fn a_wrong_file_is_an_error_that_names_it() {
    let (home, ctx) = setup();
    let file = home.write(BUDGETS, r#"{"budgets": [{"amount_usd": 0, "per": "day"}]}"#);
    let err = api::budget_at(&ctx, Some("UTC"), ts("2026-10-02T10:00:00Z")).unwrap_err();
    assert!(err.contains(&file.display().to_string()), "{err}");
    assert!(err.contains("`amount_usd` must be"), "{err}");
}

/// Notes the start of the period of each read; it has no sessions.
struct Recorder(Arc<Mutex<Vec<Option<Timestamp>>>>);

impl Adapter for Recorder {
    fn id(&self) -> Source {
        Source::ClaudeCode
    }

    fn detect(&self, _env: &Env) -> Detection {
        Detection::found(Vec::new())
    }

    fn sessions<'a>(&'a self, _env: &'a Env, filter: &'a SessionFilter) -> SessionIter<'a> {
        self.0.lock().unwrap().push(filter.since);
        Box::new(std::iter::empty())
    }
}

fn recorded(home: &TempHome) -> (Context, Arc<Mutex<Vec<Option<Timestamp>>>>) {
    let reads = Arc::new(Mutex::new(Vec::new()));
    let mut registry = Registry::new();
    registry.register(Box::new(Recorder(Arc::clone(&reads))));
    let ctx = Context {
        env: home.env(),
        registry,
    };
    (ctx, reads)
}

#[test]
fn without_a_budget_nothing_is_read_and_nothing_is_reported() {
    let home = TempHome::new();
    // Not even a broken price file matters.
    home.write(PRICES, "{");
    let (ctx, reads) = recorded(&home);
    for file in [None, Some(r#"{"budgets": []}"#)] {
        if let Some(text) = file {
            home.write(BUDGETS, text);
        }
        let answer = api::budget_at(&ctx, Some("UTC"), ts("2026-10-02T10:00:00Z")).unwrap();
        assert_eq!(answer.data.budgets, []);
        assert_eq!((answer.warnings, answer.errors.len()), (0, 0));
    }
    assert_eq!(*reads.lock().unwrap(), []);
}

#[test]
fn the_sessions_are_read_once_from_the_earliest_window_start() {
    let home = TempHome::new();
    // On 2026-10-02 the week (from 2026-09-28) starts before the month.
    home.write(
        BUDGETS,
        r#"{"budgets": [
            {"amount_usd": 1, "per": "day"},
            {"amount_usd": 1, "per": "week"},
            {"amount_usd": 1, "per": "month"}
        ]}"#,
    );
    let (ctx, reads) = recorded(&home);
    let answer = api::budget_at(&ctx, Some("UTC"), ts("2026-10-02T10:00:00Z")).unwrap();
    assert_eq!(answer.data.budgets.len(), 3);
    assert_eq!(*reads.lock().unwrap(), [Some(ts("2026-09-28T00:00:00Z"))]);
}
