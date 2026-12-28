//! A session that crosses both bounds of a period: what the analyses count of it (ADR 0014).

use crate::support::TempHome;
use agentlens_core::adapters::default_registry;
use agentlens_core::analyzers::advice::FindingKind;
use agentlens_core::api::{self, Context, Filters};

/// A Claude Code session that loads the skill `demo` at 09:00 and makes a request every hour until
/// 13:00, each with 1,000 cached and 100 new input tokens more than the one before.
fn setup() -> (TempHome, Context) {
    let home = TempHome::new();
    let line = |hour: u32, kind: &str, message: serde_json::Value| {
        serde_json::json!({"sessionId": "s1", "cwd": "/work/demo", "gitBranch": "main",
            "timestamp": format!("2026-10-01T{hour:02}:00:00Z"), "type": kind,
            "requestId": format!("r{hour}"), "message": message})
    };
    let request = |hour: u32, content: serde_json::Value| {
        let usage = serde_json::json!({"input_tokens": 100, "output_tokens": 10,
            "cache_read_input_tokens": 1_000 * (hour - 8), "cache_creation_input_tokens": 0});
        line(
            hour,
            "assistant",
            serde_json::json!({"id": format!("m{hour}"), "role": "assistant",
                "model": "claude-test-1", "content": content, "usage": usage}),
        )
    };
    let tool = serde_json::json!([{"type": "tool_use", "id": "t1", "name": "Skill", "input": {"skill": "demo"}}]);
    let mut body = line(
        9,
        "user",
        serde_json::json!({"role": "user", "content": [{"type": "text", "text":
            format!("Base directory for this skill: /home/x/.claude/skills/demo\n\n{}", "x".repeat(400))}]}),
    );
    body["isMeta"] = true.into();
    body["sourceToolUseID"] = "t1".into();
    let mut lines = vec![request(9, tool), body];
    lines
        .extend((10..=13).map(|h| request(h, serde_json::json!([{"type": "text", "text": "ok"}]))));
    let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    home.write(
        ".claude/projects/-work-demo/s1.jsonl",
        lines.join("\n") + "\n",
    );
    for name in ["demo", "idle"] {
        home.write(
            &format!(".claude/skills/{name}/SKILL.md"),
            format!("---\nname: {name}\ndescription: Does {name} things\n---\nbody"),
        );
    }
    home.write(
        ".config/agentlens/prices.json",
        r#"{"claude-test": {"input": 1, "output": 2, "cache_read": 0.5, "cache_write": 1.5}}"#,
    );
    let ctx = Context {
        env: home.env(),
        registry: default_registry(),
    };
    (home, ctx)
}

fn period(since: Option<u32>, until: Option<u32>) -> Filters {
    let at = |h: u32| format!("2026-10-01T{h:02}:30:00Z");
    Filters {
        since: since.map(at),
        until: until.map(at),
        tz: Some("UTC".into()),
        ..Filters::default()
    }
}

#[test]
fn the_period_cost_of_the_tips_is_the_total_of_cost() {
    let (_home, ctx) = setup();
    // By hand for 10:30 to 12:30: 2 × 100 input, 2 × 10 output and 3,000 + 4,000 cache read tokens.
    let expected = [
        (None, None, 0.0081),
        (Some(10), Some(12), 0.00374),
        (Some(11), None, 0.00474),
        (None, Some(11), 0.00336),
    ];
    for (since, until, usd) in expected {
        let f = period(since, until);
        let cost = api::cost(&ctx, &f, "model", None, &[]).unwrap().data.report;
        let tips = api::tips(&ctx, &f, 5)
            .unwrap()
            .data
            .period_cost_usd
            .unwrap();
        assert!(
            (cost.total.total_usd() - usd).abs() < 1e-9,
            "{since:?} {until:?}: {:?}",
            cost.total
        );
        assert!((tips - usd).abs() < 1e-9, "{since:?} {until:?}: {tips}");
    }
}

#[test]
fn a_skill_that_is_still_carried_is_unused_nowhere() {
    let (_home, ctx) = setup();
    let f = period(Some(10), Some(12));

    let skills = api::skills(&ctx, &f).unwrap().data.report;
    let demo = skills.skills.iter().find(|s| s.name == "demo").unwrap();
    assert_eq!((demo.invocations, demo.carry.requests), (0, 2));

    let unused: Vec<String> = (api::unused(&ctx, &f).unwrap().data.items.into_iter())
        .filter(|i| i.is_unused())
        .map(|i| i.name)
        .collect();
    assert_eq!(unused, ["idle"]);

    let advice = api::advice(&ctx, &f).unwrap().data;
    let finding = (advice.findings.iter())
        .find(|f| f.kind == FindingKind::UnusedSkills)
        .unwrap();
    let names: Vec<&str> = finding.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["idle"]);
}

#[test]
fn the_context_of_a_period_inside_a_session_has_its_requests_only() {
    let (_home, ctx) = setup();
    let inside = api::context(&ctx, &period(Some(10), Some(12)))
        .unwrap()
        .data;
    assert_eq!((inside.sessions, inside.first_request.len()), (1, 0));
    let start = api::context(&ctx, &period(None, Some(10))).unwrap().data;
    let first = start.first_request.values().next().unwrap();
    assert_eq!((first.sessions, first.total_tokens), (1, 1_100));
}
