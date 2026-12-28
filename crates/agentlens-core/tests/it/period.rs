//! A period counts the requests and events made in it (ADR 0014), in every analysis that reads
//! whole sessions: the period here is 2026-10-02, and the sessions cross both of its bounds.

use crate::support::TempHome;
use agentlens_core::adapter::{Period, SessionFilter};
use agentlens_core::adapters::default_registry;
use agentlens_core::analyzers::advice::FindingKind;
use agentlens_core::analyzers::tips::Verdict;
use agentlens_core::analyzers::trend::Delta;
use agentlens_core::analyzers::{calls, compare, efficiency, flow, timeline};
use agentlens_core::api::{self, Context, Filters};
use agentlens_core::model::{
    DeliveredKind, EventKind, Hook, PermissionPrompt, Session, SessionEvents, Source, ToolCall,
    ToolStatus, Usage,
};
use agentlens_core::pipeline;
use agentlens_core::prices::PriceTable;
use jiff::Timestamp;
use serde_json::json;

const SLUG: &str = ".claude/projects/-work-demo";

fn ts(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn october_2() -> Period {
    Period {
        since: Some(ts("2026-10-02T00:00:00Z")),
        until: Some(ts("2026-10-03T00:00:00Z")),
    }
}

// --- Through the client files -------------------------------------------------------------------

/// An assistant line with one request of `input` tokens.
fn request(session: &str, at: &str, id: &str, input: u64) -> String {
    json!({"sessionId": session, "cwd": "/work/demo", "timestamp": at, "type": "assistant",
        "isSidechain": false, "requestId": id,
        "message": {"id": id, "role": "assistant", "model": "claude-sonnet-5-5",
            "content": [{"type": "text", "text": "ok"}],
            "usage": {"input_tokens": input, "output_tokens": 10,
                "cache_read_input_tokens": 100, "cache_creation_input_tokens": 5}}})
    .to_string()
}

/// `cross` has a request before the period, two in it and one after it; `before` only before.
fn setup() -> (TempHome, Context) {
    let home = TempHome::new();
    let cross = [
        request("cross", "2026-10-01T10:00:00Z", "r1", 1_000),
        request("cross", "2026-10-02T00:00:00Z", "r2", 200),
        request("cross", "2026-10-02T23:59:59Z", "r3", 30),
        request("cross", "2026-10-03T00:00:00Z", "r4", 4),
    ];
    home.write(&format!("{SLUG}/cross.jsonl"), cross.join("\n") + "\n");
    home.write(
        &format!("{SLUG}/before.jsonl"),
        request("before", "2026-10-01T09:00:00Z", "b1", 7) + "\n",
    );
    let ctx = Context {
        env: home.env(),
        registry: default_registry(),
    };
    (home, ctx)
}

fn day() -> Filters {
    Filters {
        since: Some("2026-10-02".into()),
        until: Some("2026-10-03".into()),
        tz: Some("UTC".into()),
        ..Filters::default()
    }
}

fn filter() -> SessionFilter {
    SessionFilter {
        since: october_2().since,
        until: october_2().until,
        ..SessionFilter::default()
    }
}

#[test]
fn efficiency_compare_and_cost_count_the_same_requests_and_tokens() {
    let (_h, ctx) = setup();
    let cost = api::cost(&ctx, &day(), "session", None, &[]).unwrap();
    let total = cost.data.report.total;
    assert_eq!((total.requests, total.input), (2, 230));

    let eff = api::efficiency(&ctx, &day(), "session").unwrap().data;
    let rows: Vec<_> = eff
        .cache
        .iter()
        .map(|r| (r.requests, r.input, r.cache_read, r.cache_write))
        .collect();
    assert_eq!(
        rows,
        [(
            total.requests,
            total.input,
            total.cache_read,
            total.cache_write
        )]
    );
    assert_eq!(eff.subagents[0].requests, total.requests);
    assert_eq!(eff.roles[0].requests, total.requests);
    assert_eq!((eff.roles[0].input, eff.roles[0].output), (230, 20));
    // The run's first request lies before the period: no later one takes its place.
    assert_eq!(eff.roles[0].first_request_context.count, 0);
    assert!(!eff.roles[0].first_request_context.measured);
    assert_eq!(eff.roles[0].uncached_after_first.count, 240);

    let compared = &api::compare(&ctx, &day()).unwrap().data.sources[0];
    assert_eq!(compared.sessions, 1);
    assert_eq!(compared.requests, Some(total.requests));
    assert_eq!(
        compared.input_tokens,
        Some(total.input + total.cache_read + total.cache_write)
    );
    assert_eq!(compared.output_tokens, Some(total.output));
    // The session goes on after the period, so its time is not of this one.
    assert_eq!(compared.total_duration_ms, None);
}

/// The two days up to 2026-10-04 against the two days before: `cross` runs over the border.
fn two_days() -> Filters {
    Filters {
        since: Some("2026-10-02".into()),
        until: Some("2026-10-04".into()),
        ..day()
    }
}

#[test]
fn two_adjacent_windows_add_up_to_the_whole_span() {
    let (_h, ctx) = setup();
    let trend = api::trend(&ctx, &two_days(), None).unwrap().data;
    let values = |d: &Delta| (d.before.unwrap(), d.after.unwrap());

    // `cross` made a request in both windows, `before` only in the first.
    assert_eq!(values(&trend.volume.sessions), (2.0, 1.0));
    assert_eq!(
        (
            trend.windows.against.sessions,
            trend.windows.current.sessions
        ),
        (2, 1)
    );
    assert_eq!(values(&trend.volume.requests), (2.0, 3.0));
    // Each request has 115 output and cache tokens next to its input.
    assert_eq!(values(&trend.volume.tokens), (1_237.0, 579.0));

    let span = Filters {
        since: Some("2026-09-30".into()),
        ..two_days()
    };
    let whole = api::cost(&ctx, &span, "model", None, &[])
        .unwrap()
        .data
        .report
        .total;
    assert_eq!(whole.requests, 5);
    assert_eq!(
        whole.input + whole.output + whole.cache_read + whole.cache_write,
        1_816
    );
    let (before, after) = values(&trend.cost.estimated_usd);
    assert!(before > 0.0 && after > 0.0);
    assert!((before + after - whole.estimated_usd).abs() < 1e-12);
}

#[test]
fn a_tip_check_gives_each_window_the_requests_made_in_it() {
    let home = TempHome::new();
    home.write(
        ".claude/skills/idle/SKILL.md",
        format!(
            "---\nname: idle\ndescription: {}\n---\nbody",
            "x".repeat(4_000)
        ),
    );
    // One session lists an unused skill, with 60 requests before the change and 10 after it.
    let listing = json!({"sessionId": "cross", "cwd": "/work/demo",
        "timestamp": "2026-10-01T09:00:00Z", "type": "attachment",
        "attachment": {"type": "skill_listing", "content": format!("- idle: {}", "x".repeat(4_000))}});
    let mut lines = vec![listing.to_string()];
    for (day, requests) in [("01", 60), ("02", 10)] {
        for i in 0..requests {
            let at = format!("2026-10-{day}T10:{i:02}:00Z");
            lines.push(request("cross", &at, &format!("r{day}-{i}"), 2_000));
        }
    }
    home.write(&format!("{SLUG}/cross.jsonl"), lines.join("\n") + "\n");
    let ctx = Context {
        env: home.env(),
        registry: default_registry(),
    };
    let filters = Filters {
        since: None,
        ..day()
    };
    let check = api::tips_check(&ctx, &filters, "2026-10-02", 5)
        .unwrap()
        .data;
    let w = check.windows;
    assert_eq!((w.against.sessions, w.current.sessions), (1, 1));
    let unused = check
        .checks
        .iter()
        .find(|c| c.tip.kind == FindingKind::UnusedSkills)
        .expect("the skill was a tip before the change");
    // The later window has only its own 10 requests, below the 50 a verdict needs.
    assert_eq!(unused.verdict, Verdict::TooLittleData);
    let (before, after) = (unused.before_per_1k.unwrap(), unused.after_per_1k.unwrap());
    assert!(before > 0.0 && (before - after).abs() < before * 0.01);
}

#[test]
fn the_list_has_the_session_with_the_requests_of_the_period_and_its_timeline_stays_complete() {
    let (_h, ctx) = setup();
    let list = api::sessions(&ctx, &day()).unwrap().data;
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].id.as_str(), list[0].requests), ("cross", 2));
    assert!(!list[0].ended_in_period);
    // The whole session's: the request before the period.
    assert_eq!(list[0].peak_tokens, 1_105);

    let timeline = api::timeline(&ctx, &day(), "claude-code", "cross")
        .unwrap()
        .data;
    assert_eq!(timeline.points.len(), 4);
    assert_eq!(timeline.session.requests, 4);
    let tree = api::call_tree(&ctx, &day(), "claude-code", "cross")
        .unwrap()
        .data;
    assert_eq!(tree.root.requests, 4);
}

#[test]
fn sources_count_the_events_of_the_period() {
    let (_h, ctx) = setup();
    let claude = |filter: &SessionFilter| {
        pipeline::scan_sources(&ctx.registry, &ctx.env, filter, &[Source::ClaudeCode]).remove(0)
    };
    let all = claude(&SessionFilter::default());
    let day = claude(&filter());
    assert_eq!((all.sessions, day.sessions), (2, 1));
    assert_eq!(all.events - day.events, 3, "three requests lie outside");
}

#[test]
fn the_overview_counts_the_sessions_and_events_of_the_period() {
    let (_h, ctx) = setup();
    let claude = |filters: Filters| {
        let filters = Filters {
            sources: vec!["claude-code".into()],
            ..filters
        };
        let row = api::overview(&ctx, &filters).unwrap().data.remove(0);
        (row.sessions, row.events)
    };
    assert_eq!(claude(day()), (1, 2));
    let empty_day = Filters {
        since: Some("2026-10-05".into()),
        until: Some("2026-10-06".into()),
        ..day()
    };
    assert_eq!(claude(empty_day), (0, 0));
    assert_eq!(claude(Filters::default()), (2, 5));
}

#[test]
fn a_sample_counts_by_its_own_time_also_without_a_request_in_the_period() {
    let (home, mut ctx) = setup();
    let sample = |at: &str, session: &str, bytes: u64| {
        json!({"v": 1, "at_ms": ts(at).as_millisecond(), "terminal_id": "t1", "agent": "claude",
            "session_id": session, "memory_bytes": bytes, "memory_kind": "rss",
            "cpu_percent": 10.0})
        .to_string()
    };
    let lines = [
        sample("2026-10-01T10:00:00Z", "cross", 9_000),
        sample("2026-10-02T10:00:00Z", "cross", 2_000),
        sample("2026-10-02T11:00:00Z", "before", 3_000),
        sample("2026-10-03T10:00:00Z", "cross", 8_000),
    ];
    home.write("state/resources.jsonl", lines.join("\n") + "\n");
    ctx.env = home.env().with_var(
        "POIMEN_STATE_DIR",
        home.path().join("state").to_string_lossy(),
    );
    let report = api::resources(&ctx, &day(), "session", 0).unwrap().data;
    let rows: Vec<_> = report
        .rows
        .iter()
        .map(|r| {
            (
                r.key.as_str(),
                r.peak_memory.unwrap().bytes,
                r.samples.unwrap().count,
            )
        })
        .collect();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].0.contains("before"), "{rows:?}");
    assert_eq!((rows[0].1, rows[0].2), (3_000, 1));
    assert_eq!((rows[1].1, rows[1].2), (2_000, 1));
}

// --- Events at the bounds -----------------------------------------------------------------------

fn session(id: &str, events: Vec<(&str, EventKind)>) -> SessionEvents {
    let mut s = Session::new(id, Source::ClaudeCode);
    s.started_at = events.first().map(|(at, _)| ts(at));
    s.ended_at = events.last().map(|(at, _)| ts(at));
    let mut se = SessionEvents::new(s);
    for (at, kind) in events {
        se.push(Some(ts(at)), kind);
    }
    se
}

fn usage(input: u64) -> EventKind {
    EventKind::Usage(Usage {
        model: Some("claude-sonnet-5-5".into()),
        input,
        ..Usage::default()
    })
}

fn failed(tool: &str) -> EventKind {
    EventKind::ToolCall(ToolCall {
        name: tool.into(),
        input_summary: Some("cargo build".into()),
        status: ToolStatus::Error,
        duration_ms: None,
    })
}

fn hook(kind: &str) -> EventKind {
    EventKind::Hook(Hook {
        kind: kind.into(),
        success: Some(true),
        duration_ms: Some(5),
    })
}

const BEFORE: &str = "2026-10-01T12:00:00Z";
const IN: &str = "2026-10-02T12:00:00Z";
const AFTER: &str = "2026-10-03T12:00:00Z";

#[test]
fn tool_errors_and_retry_loops_count_by_their_own_time() {
    // The loop of `Bash` is completed in the period, that of `Read` after it.
    let se = session(
        "s",
        vec![
            (BEFORE, failed("Bash")),
            (BEFORE, failed("Bash")),
            (IN, failed("Bash")),
            (IN, failed("Read")),
            (IN, failed("Read")),
            (AFTER, failed("Read")),
        ],
    );
    let report = flow::errors_in(&[se], &october_2());
    let tools: Vec<_> = report
        .tools
        .iter()
        .map(|t| (t.tool.as_str(), t.calls, t.errors, t.loops))
        .collect();
    assert_eq!(tools, [("Read", 2, 2, 0), ("Bash", 1, 1, 1)]);
    assert_eq!(report.loops.len(), 1);
    assert_eq!((report.loops[0].calls, report.loops[0].errors), (3, 3));

    let completed_before = session(
        "s",
        vec![
            (BEFORE, failed("Bash")),
            (BEFORE, failed("Bash")),
            (BEFORE, failed("Bash")),
            (IN, failed("Bash")),
        ],
    );
    assert!(
        flow::errors_in(&[completed_before], &october_2())
            .loops
            .is_empty()
    );
}

#[test]
fn hooks_prompts_and_compactions_count_by_their_own_time() {
    let prompt = || EventKind::PermissionPrompt(PermissionPrompt { wait_ms: Some(7) });
    let se = session(
        "s",
        vec![
            (BEFORE, usage(100)),
            (BEFORE, EventKind::Compaction),
            (BEFORE, hook("early")),
            (IN, EventKind::Compaction),
            (IN, usage(50)),
            (IN, hook("now")),
            (IN, prompt()),
            (AFTER, hook("late")),
            (AFTER, prompt()),
            (AFTER, usage(900)),
            (AFTER, EventKind::Compaction),
        ],
    );
    let sessions = [se];
    let hooks = flow::hooks_in(&sessions, &october_2());
    let names: Vec<_> = hooks.hooks.iter().map(|h| h.hook.as_str()).collect();
    assert_eq!(names, ["now"]);
    assert_eq!(hooks.permissions[0].prompts, 1);

    let row = &flow::growth_in(&sessions, &october_2(), &PriceTable::bundled()).sessions[0];
    // The compaction in the period carries the size of the request before it.
    assert_eq!((row.requests, row.compactions.clone()), (1, vec![100]));
    // Context sizes are those of the whole session, which does not end here.
    assert_eq!((row.first_tokens, row.peak_tokens), (100, 900));
    assert!(!row.ended_in_period);
}

#[test]
fn a_source_with_hooks_outside_the_period_still_records_them() {
    let se = session("s", vec![(BEFORE, hook("early")), (IN, usage(1))]);
    let hooks = flow::hooks_in(&[se], &october_2());
    assert!(hooks.hooks.is_empty() && hooks.unavailable.is_empty());
}

#[test]
fn compare_takes_session_times_from_the_sessions_that_end_in_the_period() {
    let ends = session("ends", vec![(BEFORE, usage(1)), (IN, failed("Bash"))]);
    let goes_on = session(
        "on",
        vec![
            (IN, usage(2)),
            (
                IN,
                EventKind::Delivered {
                    kind: DeliveredKind::Commit,
                    measured: true,
                },
            ),
            (AFTER, usage(3)),
        ],
    );
    let report = compare::analyze_in(&[ends, goes_on], &october_2(), &Default::default());
    let claude = &report.sources[0];
    assert_eq!((claude.sessions, claude.requests), (2, Some(1)));
    assert_eq!(claude.tool_calls, 1);
    assert_eq!(claude.total_duration_ms, Some(86_400_000));
    assert_eq!(claude.mean_session_ms, Some(86_400_000));
}

fn run(id: &str, parent: Option<&str>, at: &str) -> EventKind {
    EventKind::AgentRun {
        agent_id: id.into(),
        parent_agent_id: parent.map(Into::into),
        tool_use_id: None,
        agent_type: Some(id.into()),
        name: None,
        description: None,
        model: None,
        depth: Some(1),
        started_at: ts(at),
        ended_at: None,
    }
}

fn of_run(id: &str, input: u64) -> EventKind {
    EventKind::Usage(Usage {
        input,
        subagent: true,
        agent: Some(agentlens_core::model::AgentInfo {
            agent_id: Some(id.into()),
            ..Default::default()
        }),
        ..Usage::default()
    })
}

#[test]
fn a_run_counts_with_a_request_in_the_period_or_without_any_at_its_start() {
    let se = session(
        "s",
        vec![
            (BEFORE, run("over", None, BEFORE)),
            (BEFORE, of_run("over", 10)),
            (BEFORE, run("done", None, BEFORE)),
            (BEFORE, of_run("done", 99)),
            (IN, run("idle", Some("done"), IN)),
            (IN, of_run("over", 20)),
            (AFTER, run("later", None, AFTER)),
            (AFTER, of_run("later", 5)),
        ],
    );
    let sessions = [se];
    let prices = PriceTable::bundled();
    let roles = efficiency::analyze_in(
        &sessions,
        &october_2(),
        &prices,
        efficiency::CacheBy::Source,
    )
    .roles;
    let mut rows: Vec<_> = roles
        .iter()
        .map(|r| (r.role.as_str(), r.runs, r.requests))
        .collect();
    rows.sort();
    assert_eq!(rows, [("idle", 1, 0), ("over", 1, 1)]);

    let graph = calls::call_graph_in(&sessions, &october_2(), &prices);
    let edges: Vec<_> = graph
        .edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str(), e.runs, e.requests, e.input))
        .collect();
    assert_eq!(edges.len(), 2, "{edges:?}");
    assert!(edges.contains(&("main", "over", 1, 1, 20)));
    assert!(edges.contains(&("done", "idle", 1, 0, 0)));
    // The caller did not run in the period, but its edge has a node to start from.
    let done = graph.nodes.iter().find(|n| n.role == "done").unwrap();
    assert_eq!(done.runs, 0);
}

#[test]
fn a_session_whose_first_request_is_after_the_period_is_listed_without_requests() {
    let later = session("later", vec![(IN, hook("only")), (AFTER, usage(1))]);
    let never = session("never", vec![(IN, hook("only"))]);
    let listed = timeline::list_in(&[later, never], &october_2());
    let rows: Vec<_> = listed
        .iter()
        .map(|s| (s.id.as_str(), s.requests, s.ended_in_period))
        .collect();
    assert_eq!(rows, [("later", 0, false)]);
}

#[test]
fn a_role_keeps_the_session_that_started_it_with_the_requests_of_the_period() {
    let (home, ctx) = setup();
    // A workflow run of `cross` whose only request lies before the period.
    let mut run: serde_json::Value =
        serde_json::from_str(&request("cross", "2026-10-01T11:00:00Z", "w1", 500)).unwrap();
    run["isSidechain"] = true.into();
    run["agentId"] = "w1".into();
    home.write(
        &format!("{SLUG}/cross/subagents/workflows/run-1/agent-w1.jsonl"),
        format!("{run}\n"),
    );
    home.copy_fixture(
        "claude_code/workflow_subagent.meta.json",
        &format!("{SLUG}/cross/subagents/workflows/run-1/agent-w1.meta.json"),
    );
    let role = Filters {
        roles: vec!["Implement".into()],
        ..day()
    };
    let eff = api::efficiency(&ctx, &role, "session").unwrap().data;
    let requests: u64 = eff.cache.iter().map(|r| r.requests).sum();
    assert_eq!(requests, 2);
    let compared = api::compare(&ctx, &role).unwrap().data;
    assert_eq!(compared.sources[0].requests, Some(2));
    let flow = api::flow(&ctx, &role).unwrap().data;
    assert_eq!(flow.growth.sessions[0].requests, 2);
}
