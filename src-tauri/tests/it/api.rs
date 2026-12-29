use std::fs;
use std::path::Path;

use agentlens_app_lib::api::{self, Context, ExportOptions, Filters};
use agentlens_core::adapters::default_registry;
use agentlens_core::env::Env;
use serde_json::Value;
use tempfile::TempDir;

fn fixtures() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../crates/agentlens-core/tests/fixtures"
    ))
}

/// A home with a Claude Code session, a Copilot CLI session and one installed skill.
fn setup() -> (TempDir, Context) {
    let dir = tempfile::tempdir().unwrap();
    let projects = dir.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    fs::copy(
        fixtures().join("claude_code/context.jsonl"),
        projects.join("context.jsonl"),
    )
    .unwrap();
    let copilot = dir.path().join(".copilot/session-state/cp-1");
    fs::create_dir_all(&copilot).unwrap();
    fs::copy(
        fixtures().join("copilot_cli/with_store.jsonl"),
        copilot.join("events.jsonl"),
    )
    .unwrap();
    let skill = dir.path().join(".claude/skills/demo");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: demo\ndescription: Does demo things\n---\nbody",
    )
    .unwrap();
    let ctx = Context {
        env: Env::for_home(dir.path()),
        registry: default_registry(),
    };
    // A price for the fixture's model, so the period has a cost and the tips pass the threshold, and
    // its context window, which no bundled entry gives.
    let prices = agentlens_core::prices::user_file(&ctx.env);
    fs::create_dir_all(prices.parent().unwrap()).unwrap();
    fs::write(
        prices,
        r#"{"claude-test-1":{"input":3,"output":15,"cache_read":0.3,"cache_write":3.75,
            "context_window":200000}}"#,
    )
    .unwrap();
    (dir, ctx)
}

fn json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap()
}

fn keys(v: &Value) -> Vec<&str> {
    let mut k: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    k.sort();
    k
}

fn claude() -> Filters {
    Filters {
        sources: vec!["claude-code".into()],
        tz: Some("UTC".into()),
        ..Filters::default()
    }
}

#[test]
fn overview_lists_every_source_with_its_session_count() {
    let (_dir, ctx) = setup();
    let a = api::overview(&ctx, &Filters::default()).unwrap();
    let find = |id: &str| a.data.iter().find(|s| json(&s.source) == id).unwrap();
    assert!(find("claude-code").found && find("claude-code").sessions == 1);
    assert!(find("copilot-cli").found && find("copilot-cli").sessions == 1);
    assert!(!find("opencode").found);
    assert_eq!(
        keys(&json(&a)),
        ["data", "errors", "schema_version", "warnings"]
    );
}

#[test]
fn filters_restrict_sources_and_report_bad_input_readably() {
    let (_dir, ctx) = setup();
    let only = api::overview(&ctx, &claude()).unwrap();
    assert_eq!(only.data.len(), 1);
    let err = api::overview(
        &ctx,
        &Filters {
            since: Some("soon".into()),
            tz: Some("UTC".into()),
            ..Filters::default()
        },
    )
    .unwrap_err();
    assert!(err.contains("cannot parse"), "{err}");
    let err = api::overview(
        &ctx,
        &Filters {
            sources: vec!["nope".into()],
            tz: Some("UTC".into()),
            ..Filters::default()
        },
    )
    .unwrap_err();
    assert!(err.contains("unknown source"), "{err}");
    // A period that excludes the fixtures leaves nothing.
    let none = api::overview(
        &ctx,
        &Filters {
            since: Some("1h".into()),
            tz: Some("UTC".into()),
            ..Filters::default()
        },
    )
    .unwrap();
    assert!(none.data.iter().all(|s| s.sessions == 0));
}

#[test]
fn skills_context_and_flow_return_the_report_types_of_the_core() {
    let (_dir, ctx) = setup();
    let skills = api::skills(&ctx, &claude()).unwrap();
    assert_eq!(skills.data.installed_skills, 1);
    assert_eq!(skills.data.report.sessions, 1);
    let v = json(&skills);
    assert_eq!(
        keys(&v["data"]),
        ["duplicates", "installed_skills", "report"]
    );
    assert!(keys(&v["data"]["report"]).contains(&"skills"));

    let context = api::context(&ctx, &claude()).unwrap();
    assert!(context.data.rows.iter().any(|r| r.owner == "srv"));
    assert_eq!(
        keys(&json(&context)["data"]),
        ["first_request", "rows", "sessions", "unavailable"]
    );

    let flow = api::flow(&ctx, &claude()).unwrap();
    assert_eq!(
        keys(&json(&flow)["data"]),
        ["calls", "errors", "growth", "hooks"]
    );
    assert_eq!(flow.data.growth.sessions[0].peak_tokens, 1060);
}

#[test]
fn cost_efficiency_and_compare_group_as_asked() {
    let (_dir, ctx) = setup();
    let cost = api::cost(&ctx, &Filters::default(), "project", None, &[]).unwrap();
    assert!(cost.data.report.rows.iter().any(|r| r.key == "/work/demo"));
    assert!(cost.data.what_if.is_none());
    let err = api::cost(
        &ctx,
        &Filters::default(),
        "model",
        Some("no-such-model"),
        &[],
    )
    .unwrap_err();
    assert!(err.contains("no price for the what-if model"));
    let err = api::cost(&ctx, &Filters::default(), "weekday", None, &[]).unwrap_err();
    assert!(err.contains("unknown grouping"));
    let what_if = api::cost(
        &ctx,
        &Filters::default(),
        "model",
        Some("claude-haiku-4-5"),
        &[],
    )
    .unwrap();
    assert_eq!(what_if.data.what_if.unwrap().target, "claude-haiku-4-5");

    let eff = api::efficiency(&ctx, &claude(), "session").unwrap();
    assert_eq!(eff.data.cache[0].key, "context");
    assert!(api::efficiency(&ctx, &claude(), "weekday").is_err());

    let cmp = api::compare(&ctx, &Filters::default()).unwrap();
    assert_eq!(cmp.data.sources.len(), 2);
}

#[test]
fn unused_defaults_to_thirty_days_and_lists_installed_items() {
    let (_dir, ctx) = setup();
    let a = api::unused(&ctx, &claude()).unwrap();
    assert!(a.data.items.iter().any(|i| i.name == "demo"));
}

#[test]
fn sessions_and_timeline_follow_each_other() {
    let (_dir, ctx) = setup();
    let list = api::sessions(&ctx, &claude()).unwrap();
    assert_eq!(list.data.len(), 1);
    let s = &list.data[0];
    assert_eq!(
        (s.id.as_str(), s.requests, s.peak_tokens),
        ("context", 3, 1060)
    );
    let t = api::timeline(&ctx, &claude(), "claude-code", "context").unwrap();
    assert_eq!(t.data.points.len(), 3);
    assert_eq!(t.data.markers.len(), 1, "one compaction");
    assert_eq!(
        keys(&json(&t)["data"]),
        ["markers", "points", "session", "thinned_from"]
    );
    assert!(
        api::timeline(&ctx, &claude(), "claude-code", "missing")
            .unwrap_err()
            .contains("not found")
    );
    assert!(
        api::timeline(&ctx, &claude(), "nope", "x")
            .unwrap_err()
            .contains("unknown source")
    );
}

/// A home with the session `main` and its runs: a forked skill, a run with a nested one and a run
/// without a meta file.
fn call_tree_setup() -> (TempDir, Context) {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(main.join("main/subagents")).unwrap();
    fs::copy(
        fixtures().join("claude_code/main_with_subagent.jsonl"),
        main.join("main.jsonl"),
    )
    .unwrap();
    for (name, meta) in [
        ("agent-parent-1", Some("agent_depth1")),
        ("agent-a2", Some("agent_depth2")),
        ("agent-a3", Some("agent_forked_skill")),
        ("agent-a5", None),
    ] {
        fs::copy(
            fixtures().join("claude_code/subagent.jsonl"),
            main.join(format!("main/subagents/{name}.jsonl")),
        )
        .unwrap();
        if let Some(meta) = meta {
            fs::copy(
                fixtures().join(format!("claude_code/{meta}.meta.json")),
                main.join(format!("main/subagents/{name}.meta.json")),
            )
            .unwrap();
        }
    }
    let ctx = Context {
        env: Env::for_home(dir.path()),
        registry: default_registry(),
    };
    let prices = agentlens_core::prices::user_file(&ctx.env);
    fs::create_dir_all(prices.parent().unwrap()).unwrap();
    fs::write(
        prices,
        r#"{"claude-test-1":{"input":3,"output":15,"cache_read":0.3,"cache_write":3.75,
            "context_window":200000}}"#,
    )
    .unwrap();
    (dir, ctx)
}

/// The home of [`setup`] plus synthetic resource samples of poimen, tied to its Claude Code session.
fn resources_setup() -> (TempDir, Context) {
    let (dir, ctx) = setup();
    let state = dir.path().join(".local/state/poimen");
    fs::create_dir_all(&state).unwrap();
    let line = |second: u32, memory: u64, kind: &str, commands: &str| {
        // 2026-10-01T10:00:00Z, inside the session of the fixture.
        let at_ms = 1_790_848_800_000_u64 + u64::from(second) * 1000;
        format!(
            "{{\"v\":1,\"at_ms\":{at_ms},\"terminal_id\":\"t1\",\"agent\":\"claude\",\
             \"session_id\":\"context\",\"memory_bytes\":{memory},\"memory_kind\":\"{kind}\",\
             \"cpu_percent\":50,\"processes\":[{commands}]}}\n"
        )
    };
    let process = |command: &str, memory: u64, cpu: u32| {
        format!(
            "{{\"command\":\"{command}\",\"memory_bytes\":{memory},\"memory_kind\":\"pss\",\
             \"cpu_percent\":{cpu}}}"
        )
    };
    let text = line(
        0,
        524_288_000,
        "pss",
        &format!(
            "{},{}",
            process("demo-build", 314_572_800, 40),
            process("demo-test", 104_857_600, 10)
        ),
    ) + &line(
        10,
        629_145_600,
        "pss",
        &process("demo-build", 209_715_200, 20),
    );
    fs::write(state.join("resources.jsonl"), text).unwrap();
    (dir, ctx)
}

#[test]
fn the_call_tree_exports_as_the_cli_writes_it_and_only_as_json() {
    let (_dir, ctx) = call_tree_setup();
    let options = ExportOptions {
        source: Some("claude-code".into()),
        session: Some("main".into()),
        ..ExportOptions::default()
    };
    let file = api::export(&ctx, "call-tree", "json", &claude(), &options).unwrap();
    let tree = api::call_tree(&ctx, &claude(), "claude-code", "main").unwrap();
    // What `flow --section calls --session main --format json` prints.
    let cli = serde_json::to_string_pretty(&serde_json::json!({ "call_tree": tree.data })).unwrap();
    assert_eq!(file.content, cli);
    assert!(file.suggested_name.starts_with("agentlens-call-tree-"));

    let err = api::export(&ctx, "call-tree", "csv", &claude(), &options).unwrap_err();
    assert!(err.contains("cannot be exported as CSV"), "{err}");
    let none = ExportOptions::default();
    let err = api::export(&ctx, "call-tree", "json", &claude(), &none).unwrap_err();
    assert!(err.contains("choose a session"), "{err}");
    let gone = ExportOptions {
        session: Some("gone".into()),
        ..options
    };
    let err = api::export(&ctx, "call-tree", "json", &claude(), &gone).unwrap_err();
    assert!(err.contains("not found"), "{err}");
}

#[test]
fn resources_group_as_asked_and_export_as_json_and_csv() {
    let (_dir, ctx) = resources_setup();
    let by_session = api::resources(&ctx, &claude(), "session", 10).unwrap();
    assert_eq!(by_session.data.rows[0].key, "context");
    assert_eq!(by_session.data.sessions_with_data, 1);
    let err = api::resources(&ctx, &claude(), "model", 10).unwrap_err();
    assert!(err.contains("unknown grouping"), "{err}");

    let options = ExportOptions {
        by: Some("project".into()),
        ..ExportOptions::default()
    };
    let export =
        |format: &str| api::export(&ctx, "resources", format, &claude(), &options).unwrap();
    let parsed: Value = serde_json::from_str(&export("json").content).unwrap();
    let shown = api::resources(&ctx, &claude(), "project", 25).unwrap();
    assert_eq!(parsed, json(&shown.data));
    let csv = export("csv").content;
    assert!(csv.starts_with("key,sessions,"), "{csv}");
    assert!(csv.contains("work/demo"), "{csv}");
}

/// The home of [`setup`] with budgets: a month that the Claude Code session exceeds and a week of
/// Copilot CLI without a request.
fn budget_setup() -> (TempDir, Context) {
    let (dir, ctx) = setup();
    let budgets = agentlens_core::budgets::user_file(&ctx.env);
    fs::create_dir_all(budgets.parent().unwrap()).unwrap();
    fs::write(
        budgets,
        r#"{"budgets":[
            {"name":"all agents","amount_usd":0.001,"per":"month"},
            {"amount_usd":25,"per":"week","source":"copilot-cli"}
        ]}"#,
    )
    .unwrap();
    (dir, ctx)
}

fn budget_sample() -> String {
    let (_dir, ctx) = budget_setup();
    // Inside the month of the Claude Code fixture.
    let now = "2026-10-15T00:00:00Z".parse().unwrap();
    serde_json::to_string_pretty(&api::budget_at(&ctx, Some("UTC"), now).unwrap()).unwrap()
}

/// The JSON the frontend receives is a contract: the TypeScript types mirror it
/// and its unit tests read these samples. Run with `UPDATE_SAMPLES=1` to rewrite them.
#[test]
fn json_samples_for_the_frontend_are_up_to_date() {
    let (dir, ctx) = setup();
    let (_tree_dir, tree_ctx) = call_tree_setup();
    // The samples hold days: the zone of the machine must not change them.
    let all = Filters {
        tz: Some("UTC".into()),
        ..Filters::default()
    };
    let (resource_dir, resource_ctx) = resources_setup();
    let samples: Vec<(&str, String)> = vec![
        (
            "overview",
            serde_json::to_string_pretty(&api::overview(&ctx, &all).unwrap()).unwrap(),
        ),
        (
            "skills",
            serde_json::to_string_pretty(&api::skills(&ctx, &all).unwrap()).unwrap(),
        ),
        (
            "advice",
            serde_json::to_string_pretty(&api::advice(&ctx, &all).unwrap()).unwrap(),
        ),
        (
            "tips",
            serde_json::to_string_pretty(&api::tips(&ctx, &all, 5).unwrap()).unwrap(),
        ),
        (
            "context",
            serde_json::to_string_pretty(&api::context(&ctx, &all).unwrap()).unwrap(),
        ),
        (
            "unused",
            // A fixed period: without one, unused looks back DEFAULT_PERIOD_DAYS from now and the fixtures age out.
            // The 30 days up to 2026-10-13 hold the Claude Code session, not the Copilot one of July.
            serde_json::to_string_pretty(
                &api::unused(
                    &ctx,
                    &Filters {
                        since: Some("2026-09-13".into()),
                        until: Some("2026-10-13".into()),
                        tz: Some("UTC".into()),
                        ..Filters::default()
                    },
                )
                .unwrap(),
            )
            .unwrap(),
        ),
        (
            "flow",
            serde_json::to_string_pretty(&api::flow(&ctx, &all).unwrap()).unwrap(),
        ),
        (
            "cost",
            serde_json::to_string_pretty(
                &api::cost(
                    &ctx,
                    &all,
                    "model",
                    Some("claude-haiku-4-5"),
                    &["skill:demo".to_owned()],
                )
                .unwrap(),
            )
            .unwrap(),
        ),
        ("budget", budget_sample()),
        (
            "live",
            serde_json::to_string_pretty(
                // Five minutes after the last event of the Claude Code fixture.
                &api::live_at(&ctx, &all, 15, "2026-10-02T09:05:00Z".parse().unwrap()).unwrap(),
            )
            .unwrap(),
        ),
        (
            "efficiency",
            serde_json::to_string_pretty(&api::efficiency(&ctx, &all, "source").unwrap()).unwrap(),
        ),
        (
            "resources",
            serde_json::to_string_pretty(
                &api::resources(&resource_ctx, &claude(), "session", 25).unwrap(),
            )
            .unwrap()
            .replace(
                &resource_dir
                    .path()
                    .display()
                    .to_string()
                    .replace('\\', "\\\\"),
                "/home/user",
            ),
        ),
        (
            "compare",
            serde_json::to_string_pretty(&api::compare(&ctx, &all).unwrap()).unwrap(),
        ),
        (
            "sessions",
            serde_json::to_string_pretty(&api::sessions(&ctx, &all).unwrap()).unwrap(),
        ),
        (
            "timeline",
            serde_json::to_string_pretty(
                &api::timeline(&ctx, &claude(), "claude-code", "context").unwrap(),
            )
            .unwrap(),
        ),
        (
            "trend",
            serde_json::to_string_pretty(
                &api::trend(
                    &ctx,
                    &Filters {
                        since: Some("2026-10-01".into()),
                        until: Some("2026-10-15".into()),
                        tz: Some("UTC".into()),
                        ..Filters::default()
                    },
                    Some((
                        "2026-07-01T00:00:00Z".parse().unwrap(),
                        "2026-07-31T00:00:00Z".parse().unwrap(),
                    )),
                )
                .unwrap(),
            )
            .unwrap(),
        ),
        (
            "call_tree",
            serde_json::to_string_pretty(
                &api::call_tree(&tree_ctx, &claude(), "claude-code", "main").unwrap(),
            )
            .unwrap(),
        ),
        (
            "calls",
            serde_json::to_string_pretty(&api::flow(&tree_ctx, &claude()).unwrap()).unwrap(),
        ),
        (
            "cli_tools",
            serde_json::to_string_pretty(&cli_tools_sample()).unwrap(),
        ),
    ];
    let home = dir.path().display().to_string().replace('\\', "\\\\");
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/app/core/samples");
    for (name, text) in samples {
        let text = text.replace(&home, "/home/user") + "\n";
        let path = target.join(format!("{name}.json"));
        if std::env::var_os("UPDATE_SAMPLES").is_some() {
            fs::create_dir_all(&target).unwrap();
            fs::write(&path, &text).unwrap();
        } else {
            let have = fs::read_to_string(&path).unwrap_or_else(|_| {
                panic!("{} is missing; run with UPDATE_SAMPLES=1", path.display())
            });
            assert_eq!(
                have, text,
                "{name}.json is outdated; run with UPDATE_SAMPLES=1"
            );
        }
    }
}

#[test]
fn exports_are_the_json_the_cli_prints_and_the_report_file() {
    let (_dir, ctx) = setup();
    let none = ExportOptions::default();

    // The skills JSON is the report of `agentlens skills --format json`.
    let file = api::export(&ctx, "skills", "json", &claude(), &none).unwrap();
    let shown = api::skills(&ctx, &claude()).unwrap();
    let parsed: Value = serde_json::from_str(&file.content).unwrap();
    assert_eq!(parsed, json(&shown.data.report));
    assert!(file.suggested_name.starts_with("agentlens-skills-"));
    assert!(file.suggested_name.ends_with(".json"));

    // The HTML is the report file: the data is embedded and the placeholder is gone.
    let html = api::export(&ctx, "skills", "html", &claude(), &none).unwrap();
    assert!(html.content.starts_with("<!doctype html>") || html.content.contains("<html"));
    assert!(!html.content.contains("__REPORT_DATA__"));
    assert!(html.suggested_name.starts_with("agentlens-report-"));
    assert_eq!(
        api::export_file_name("skills", "html", Some("UTC"))[..17],
        html.suggested_name[..17]
    );

    // Every other view exports what it shows.
    for view in [
        "overview",
        "advice",
        "context",
        "unused",
        "flow",
        "compare",
        "cost",
        "efficiency",
    ] {
        let file = api::export(&ctx, view, "json", &claude(), &none).unwrap();
        serde_json::from_str::<Value>(&file.content).unwrap();
    }
    let by_project = ExportOptions {
        by: Some("project".into()),
        ..ExportOptions::default()
    };
    let cost = api::export(&ctx, "cost", "json", &claude(), &by_project).unwrap();
    let shown = api::cost(&ctx, &claude(), "project", None, &[]).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&cost.content).unwrap(),
        json(&shown.data)
    );
}

#[test]
fn an_export_that_cannot_be_made_says_why() {
    let (_dir, ctx) = setup();
    let none = ExportOptions::default();
    let err = api::export(&ctx, "context", "html", &claude(), &none).unwrap_err();
    assert!(err.contains("only the skills view"), "{err}");
    let err = api::export(&ctx, "context", "xml", &claude(), &none).unwrap_err();
    assert!(err.contains("unknown format"), "{err}");
    let err = api::export(&ctx, "nothing", "json", &claude(), &none).unwrap_err();
    assert!(err.contains("cannot be exported"), "{err}");
}

#[test]
fn csv_exports_have_the_columns_of_the_cli() {
    let (_dir, ctx) = setup();
    let none = ExportOptions::default();
    let header = |view: &str, options: &ExportOptions| {
        let file = api::export(&ctx, view, "csv", &claude(), options).unwrap();
        assert!(file.suggested_name.ends_with(".csv"), "{view}");
        file.content.lines().next().unwrap().to_owned()
    };
    assert!(header("skills", &none).starts_with("skill,in_inventory,uses,sessions,load_tokens"));
    assert!(header("advice", &none).starts_with("finding,skill,tokens,tokens_measured,requests"));
    assert!(header("context", &none).starts_with("source,project,kind,owner,items"));
    assert!(header("unused", &none).starts_with("kind,name,project,clients,uses"));
    assert!(header("compare", &none).starts_with("source,sessions,requests,input_tokens"));
    assert!(header("efficiency", &none).starts_with("key,source,requests,input_tokens"));
    assert!(header("cost", &none).starts_with("model,requests,input_tokens"));

    let by_project = ExportOptions {
        by: Some("project".into()),
        ..ExportOptions::default()
    };
    assert!(header("cost", &by_project).starts_with("project,requests"));

    // The flow view exports the tab it shows.
    for (section, first) in [
        ("growth", "source,session,project,model"),
        ("errors", "source,tool,calls,errors"),
        ("hooks", "source,hook,runs,failures"),
        ("calls", "from,to,linked,runs,sessions"),
    ] {
        let options = ExportOptions {
            section: Some(section.into()),
            ..ExportOptions::default()
        };
        assert!(header("flow", &options).starts_with(first), "{section}");
    }
}

#[test]
fn unused_csv_follows_the_all_toggle_and_overview_has_no_csv() {
    let (_dir, ctx) = setup();
    let rows = |all: bool| {
        let options = ExportOptions {
            all: Some(all),
            ..ExportOptions::default()
        };
        let file = api::export(&ctx, "unused", "csv", &claude(), &options).unwrap();
        file.content.lines().count()
    };
    let shown = api::unused(&ctx, &claude()).unwrap();
    let unused_only = shown.data.items.iter().filter(|i| i.uses == 0).count();
    assert_eq!(rows(false), 1 + unused_only);
    assert_eq!(rows(true), 1 + shown.data.items.len());

    let err = api::export(
        &ctx,
        "overview",
        "csv",
        &claude(),
        &ExportOptions::default(),
    )
    .unwrap_err();
    assert!(err.contains("cannot be exported as CSV"), "{err}");
    let bad = ExportOptions {
        section: Some("everything".into()),
        ..ExportOptions::default()
    };
    let err = api::export(&ctx, "flow", "csv", &claude(), &bad).unwrap_err();
    assert!(err.contains("unknown section"), "{err}");
}

/// The status of the command line tools as the sample shows it, set field by field so that it is the
/// same on every platform (the real status depends on the platform and its PATH). Samples never offer
/// the action: the page outside Tauri has no binaries to link.
fn cli_tools_sample() -> api::Answer<api::CliTools> {
    use agentlens_core::cli_tools::{Method, ProfileLine, State, Tool};
    use std::path::PathBuf;
    let line = r#"export PATH="$HOME/.local/bin:$PATH""#.to_string();
    let tool = |name: &str| Tool {
        name: name.to_string(),
        path: PathBuf::from(format!("/home/user/.local/bin/{name}")),
        target: PathBuf::from(format!("/home/user/app/{name}")),
        state: State::Missing,
        action: None,
        error: None,
    };
    api::Answer {
        schema_version: agentlens_core::report::SCHEMA_VERSION,
        data: api::CliTools {
            supported: true,
            offered: false,
            method: Method::Symlink,
            dir: PathBuf::from("/home/user/.local/bin"),
            created_dir: false,
            on_path: false,
            profile_lines: vec![
                ProfileLine {
                    shell: "zsh".to_string(),
                    file: "~/.zshrc".to_string(),
                    line: line.clone(),
                },
                ProfileLine {
                    shell: "bash".to_string(),
                    file: "~/.bashrc".to_string(),
                    line,
                },
            ],
            tools: vec![tool("agentlens"), tool("agentlens-mcp")],
            foreign: Vec::new(),
            note: None,
            error: None,
        },
        warnings: 0,
        errors: Vec::new(),
    }
}

#[test]
fn the_cli_tools_sample_has_the_shape_of_a_real_status() {
    let (dir, ctx) = setup();
    let real = json(&api::cli_tools_status(&ctx, &dir.path().join("app")).unwrap());
    let sample = json(&cli_tools_sample());
    assert_eq!(keys(&real), keys(&sample));
    assert_eq!(keys(&real["data"]), keys(&sample["data"]));
    assert_eq!(
        keys(&real["data"]["tools"][0]),
        keys(&sample["data"]["tools"][0])
    );
}

#[test]
fn cli_tools_answers_have_the_shape_of_the_typescript_types() {
    let (dir, ctx) = setup();
    let bin = dir.path().join("app");
    fs::create_dir_all(&bin).unwrap();
    let status = json(&api::cli_tools_status(&ctx, &bin).unwrap());
    assert_eq!(
        keys(&status["data"]),
        [
            "created_dir",
            "dir",
            "error",
            "foreign",
            "method",
            "note",
            "offered",
            "on_path",
            "profile_lines",
            "supported",
            "tools"
        ]
    );
    assert_eq!(
        keys(&status["data"]["tools"][0]),
        ["action", "error", "name", "path", "state", "target"]
    );
    assert!(status["errors"].as_array().unwrap().is_empty());
    // Nothing is written by the status.
    assert!(!dir.path().join(".local/bin").exists());
}

#[test]
fn an_export_without_a_path_writes_nothing() {
    let (_dir, ctx) = setup();
    let none = ExportOptions::default();
    for path in ["", "  \t"] {
        let err =
            api::export_to(&ctx, "context", "csv", &claude(), &none, path.into()).unwrap_err();
        assert_eq!(err, "no file was chosen");
        assert!(!Path::new(path).exists());
    }
}

#[test]
fn an_export_that_cannot_be_written_names_the_path() {
    let (dir, ctx) = setup();
    let none = ExportOptions::default();
    let path = dir.path().join("missing/out.csv").display().to_string();
    let err = api::export_to(&ctx, "context", "csv", &claude(), &none, path.clone()).unwrap_err();
    assert!(err.starts_with(&format!("cannot write {path}: ")), "{err}");
    assert!(!Path::new(&path).exists());
}

#[test]
fn a_written_export_holds_exactly_the_bytes_of_the_export() {
    let (dir, ctx) = setup();
    let none = ExportOptions::default();
    let path = dir.path().join("out.csv").display().to_string();
    let file = api::export(&ctx, "context", "csv", &claude(), &none).unwrap();
    let done = api::export_to(&ctx, "context", "csv", &claude(), &none, path.clone()).unwrap();
    assert_eq!(fs::read(&path).unwrap(), file.content.as_bytes());
    assert_eq!(done.bytes, file.content.len());
    assert_eq!(done.path, path);
    assert_eq!(done.warnings, file.warnings);
    assert_eq!(done.errors, file.errors);
}
