//! Talks to the real binary over stdio, the way an MCP client does: a home with fixture sessions,
//! JSON-RPC messages as lines on stdin, the answers as lines on stdout.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::process::agentlens_mcp;

fn fixtures() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../agentlens-core/tests/fixtures"
    ))
}

/// A home with a Claude Code session, a Copilot CLI session and one installed skill.
fn home() -> TempDir {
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
    dir
}

/// The running server and the lines it writes.
struct Client {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
    next_id: u64,
}

impl Client {
    fn start(home: &Path) -> Client {
        let mut child = agentlens_mcp(home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout: ChildStdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut client = Client {
            child,
            stdin,
            lines,
            next_id: 1,
        };
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"}
            }),
        );
        assert!(init.get("result").is_some(), "initialize: {init}");
        client.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        client
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap();
        self.stdin.flush().unwrap();
    }

    /// Sends a request and returns the response with the same id.
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .lines
                .recv_timeout(Duration::from_secs(30))
                .expect("the server did not answer");
            let value: Value = serde_json::from_str(&line).expect("a JSON-RPC line");
            if value.get("id") == Some(&json!(id)) {
                return value;
            }
        }
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let response = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        response["result"].clone()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const TOOLS: [&str; 17] = [
    "sources",
    "skills",
    "advice",
    "tips",
    "context",
    "unused",
    "flow",
    "cost",
    "budget",
    "efficiency",
    "compare",
    "resources",
    "trend",
    "sessions",
    "timeline",
    "call_tree",
    "status",
];

#[test]
fn lists_one_read_only_tool_per_analysis() {
    let home = home();
    let mut client = Client::start(home.path());
    let list = client.request("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().expect("tools");
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort_unstable();
    let mut expected = TOOLS.to_vec();
    expected.sort_unstable();
    assert_eq!(names, expected);
    for tool in tools {
        assert_eq!(
            tool["annotations"]["readOnlyHint"], true,
            "{} must be read-only",
            tool["name"]
        );
        assert_eq!(
            tool["annotations"]["openWorldHint"], false,
            "{}",
            tool["name"]
        );
        assert!(!tool["description"].as_str().unwrap().is_empty());
    }
}

/// The names in backticks between `start` and the next `)` of `text`.
fn listed<'a>(text: &'a str, start: &str) -> Vec<&'a str> {
    let (_, list) = text.split_once(start).expect(start);
    let (list, _) = list.split_once(')').expect("the end of the list");
    let mut names: Vec<&str> = list.split(", ").map(|n| n.trim_matches('`')).collect();
    names.sort_unstable();
    names
}

#[test]
fn the_compatibility_page_names_every_tool_prompt_and_resource() {
    const PAGE: &str = include_str!("../../../../docs/guide/compatibility.md");
    let row = PAGE
        .lines()
        .find(|line| line.starts_with("| **MCP**"))
        .expect("the MCP row");
    let home = tempfile::tempdir().unwrap();
    let mut client = Client::start(home.path());
    for (method, key, start) in [
        ("tools/list", "tools", "the tools ("),
        ("prompts/list", "prompts", "the prompts ("),
    ] {
        let list = client.request(method, json!({}));
        let mut served: Vec<&str> = list["result"][key]
            .as_array()
            .expect(key)
            .iter()
            .map(|item| item["name"].as_str().unwrap())
            .collect();
        served.sort_unstable();
        assert_eq!(listed(row, start), served, "{key}");
    }
    let list = client.request("resources/list", json!({}));
    let resources = list["result"]["resources"].as_array().expect("resources");
    assert!(!resources.is_empty());
    for resource in resources {
        let uri = resource["uri"].as_str().unwrap();
        assert!(row.contains(&format!("`{uri}`")), "{uri} is not named");
    }
}

#[test]
fn a_tool_returns_what_the_application_shows() {
    let home = home();
    let mut client = Client::start(home.path());
    let result = client.call("skills", json!({"sources": ["claude-code"]}));
    assert_eq!(result["isError"], false, "{result}");
    let structured = &result["structuredContent"];
    assert!(
        structured["data"]["report"]["skills"].is_array(),
        "{structured}"
    );
    assert!(
        structured["schema_version"]
            .as_u64()
            .is_some_and(|v| v >= 2),
        "the result says which version of the layout it has: {structured}"
    );
    assert!(structured["warnings"].is_u64());
    assert!(structured["errors"].is_array());
    // The same JSON as the text content, for clients that only read text.
    let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(&text, structured);

    let sources = client.call("sources", json!({}));
    let list = sources["structuredContent"]["data"].as_array().unwrap();
    assert!(
        list.iter()
            .any(|s| s["source"] == "claude-code" && s["found"] == true)
    );
}

#[test]
fn the_budget_tool_returns_the_use_of_each_budget() {
    let home = home();
    let mut client = Client::start(home.path());
    let empty = client.call("budget", json!({}));
    assert_eq!(empty["isError"], false, "{empty}");
    assert_eq!(empty["structuredContent"]["data"], json!({"budgets": []}));

    let config = home.path().join(".config/agentlens");
    fs::create_dir_all(&config).unwrap();
    let file = config.join("budgets.json");
    fs::write(&file, r#"{"budgets": [{"amount_usd": 5, "per": "month"}]}"#).unwrap();
    let result = client.call("budget", json!({"tz": "Pacific/Kiritimati"}));
    assert_eq!(result["isError"], false, "{result}");
    let budget = &result["structuredContent"]["data"]["budgets"][0];
    assert_eq!(budget["name"], "month", "{result}");
    assert_eq!(budget["amount_usd"], 5.0);
    assert!(budget["since"].as_str().unwrap().ends_with("T10:00:00Z"));

    fs::write(&file, "{").unwrap();
    let broken = client.call("budget", json!({}));
    assert_eq!(broken["isError"], true, "{broken}");
}

#[test]
fn the_status_tool_answers_what_the_current_session_costs() {
    let dir = tempfile::tempdir().unwrap();
    let projects = dir.path().join(".claude/projects/-work-demo");
    fs::create_dir_all(&projects).unwrap();
    let work = dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let line = json!({"sessionId": "now", "cwd": work, "type": "assistant",
        "timestamp": jiff::Timestamp::now().to_string(), "requestId": "r",
        "message": {"id": "m", "role": "assistant", "model": "made-up", "content": [],
            "usage": {"input_tokens": 7, "output_tokens": 0}}});
    fs::write(projects.join("now.jsonl"), format!("{line}\n")).unwrap();
    // The server runs in the directory of the test, which is no directory of the session.
    let mut client = Client::start(dir.path());
    let mut data = |arguments: Value| {
        let result = client.call("status", arguments);
        assert_eq!(result["isError"], false, "{result}");
        result["structuredContent"]["data"].clone()
    };
    assert_eq!(data(json!({})), Value::Null);
    assert_eq!(data(json!({"directory": work}))["input"], 7);
    assert_eq!(data(json!({"session": "now", "source": ""}))["id"], "now");
    assert_eq!(
        data(json!({"session": "now", "source": "opencode"})),
        Value::Null
    );
}

#[test]
fn the_efficiency_tool_carries_the_roles_table() {
    let home = home();
    let mut client = Client::start(home.path());
    let result = client.call("efficiency", json!({"sources": ["claude-code"]}));
    assert_eq!(result["isError"], false, "{result}");
    let roles = result["structuredContent"]["data"]["roles"]
        .as_array()
        .expect("roles in the efficiency result");
    assert!(
        roles
            .iter()
            .any(|r| r["role"] == "main" && r["kind"] == "main"),
        "{roles:?}"
    );
}

#[test]
fn a_bad_filter_is_an_error_the_agent_can_read() {
    let home = home();
    let mut client = Client::start(home.path());
    let result = client.call("context", json!({"since": "soon"}));
    assert_eq!(result["isError"], true, "{result}");
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("cannot parse"),
        "{result}"
    );
    let result = client.call("cost", json!({"by": "weather"}));
    assert_eq!(result["isError"], true);
}

#[test]
fn until_closes_the_period() {
    // The Claude Code session of the home ran on 2026-10-02 at 09:00.
    let home = home();
    let mut client = Client::start(home.path());
    let sessions = |client: &mut Client, args: Value| {
        let r = client.call("sessions", args);
        assert_eq!(r["isError"], false, "{r}");
        r["structuredContent"]["data"].as_array().unwrap().len()
    };
    let base = |extra: Value| {
        let mut v = json!({"sources": ["claude-code"]});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        v
    };
    assert_eq!(sessions(&mut client, base(json!({}))), 1);
    assert_eq!(
        sessions(&mut client, base(json!({"until": "2026-10-03"}))),
        1
    );
    assert_eq!(
        sessions(&mut client, base(json!({"until": "2026-10-02"}))),
        0
    );
    assert_eq!(
        sessions(
            &mut client,
            base(json!({"since": "2026-10-01", "until": "2026-10-03"}))
        ),
        1
    );
    // The cost tool takes it too: the session inside the period is counted, the one outside is not.
    let mut cost = |extra: Value| {
        let r = client.call("cost", base(extra));
        assert_eq!(r["isError"], false, "{r}");
        r["structuredContent"]["data"]["report"].clone()
    };
    let all = cost(json!({}));
    assert!(!all["rows"].as_array().unwrap().is_empty(), "{all}");
    assert_eq!(cost(json!({"until": "2026-10-03"})), all);
    let none = cost(json!({"until": "2026-10-02"}));
    assert!(none["rows"].as_array().unwrap().is_empty(), "{none}");
    assert_ne!(none["total"], all["total"]);
    let days =
        cost(json!({"by": "day", "tz": "UTC", "since": "2026-10-01", "until": "2026-10-04"}));
    let keys: Vec<&str> = days["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["2026-10-01", "2026-10-02", "2026-10-03"], "{days}");
    assert_eq!(days["total"]["requests"], all["total"]["requests"]);
}

#[test]
fn the_tz_parameter_decides_which_instant_a_date_is() {
    // The Claude Code session of the home ran on 2026-10-02 at 09:00 UTC.
    let home = home();
    let mut client = Client::start(home.path());
    let mut count = |tz: &str| {
        let r = client.call(
            "sessions",
            json!({"sources": ["claude-code"], "tz": tz, "since": "2026-10-02", "until": "2026-10-03"}),
        );
        assert_eq!(r["isError"], false, "{r}");
        r["structuredContent"]["data"].as_array().unwrap().len()
    };
    assert_eq!(count("UTC"), 1);
    // UTC-11: the day starts at 11:00 UTC.
    assert_eq!(count("Pacific/Pago_Pago"), 0);

    for (tool, args) in [
        ("sessions", json!({"tz": "Mars/Olympus"})),
        (
            "trend",
            json!({"tz": "Mars/Olympus", "against": "2026-09-01..2026-10-01"}),
        ),
    ] {
        let r = client.call(tool, args);
        assert_eq!(r["isError"], true, "{r}");
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("tz: unknown time zone"), "{text}");
    }
}

#[test]
fn a_relative_until_counts_back_from_now() {
    let home = home();
    let mut client = Client::start(home.path());
    let mut count = |args: Value| {
        let r = client.call("sessions", args);
        assert_eq!(r["isError"], false, "{r}");
        r["structuredContent"]["data"].as_array().unwrap().len()
    };
    // The session is from October 2026: an hour ago is after it, 3000 days ago long before.
    assert_eq!(
        count(json!({"sources": ["claude-code"], "since": "3000d", "until": "1h"})),
        1
    );
    assert_eq!(
        count(json!({"sources": ["claude-code"], "until": "3000d"})),
        0
    );
}

#[test]
fn the_cost_tool_prices_out_the_items_of_without() {
    let home = home();
    let mut client = Client::start(home.path());
    let result = client.call(
        "cost",
        json!({"by": "model", "without": ["skill:demo", "skill:nothing"]}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let without = &result["structuredContent"]["data"]["without"];
    assert_eq!(without["rows"][0]["item"], "demo", "{without}");
    assert_eq!(without["rows"][0]["kind"], "skill");
    assert_eq!(without["rows"][0]["tokens"]["measured"], false);
    assert_eq!(
        without["warnings"].as_array().unwrap().len(),
        1,
        "{without}"
    );
    let bad = client.call("cost", json!({"without": ["nonsense"]}));
    assert_eq!(bad["isError"], true, "{bad}");
}

#[test]
fn until_not_after_since_is_an_error_the_agent_can_read() {
    let home = home();
    let mut client = Client::start(home.path());
    let result = client.call(
        "cost",
        json!({"since": "2026-10-02", "until": "2026-10-01"}),
    );
    assert_eq!(result["isError"], true, "{result}");
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("until"),
        "{result}"
    );
    let result = client.call("context", json!({"until": "soon"}));
    assert_eq!(result["isError"], true, "{result}");
}

#[test]
fn every_tool_answers_on_fixture_sessions() {
    let home = home();
    let mut client = Client::start(home.path());
    for tool in TOOLS
        .iter()
        // `status` answers null without a current session: it has its own test.
        .filter(|t| !["timeline", "call_tree", "status"].contains(t))
    {
        let result = client.call(tool, json!({"sources": ["claude-code"]}));
        assert_eq!(result["isError"], false, "{tool}: {result}");
        let data = &result["structuredContent"]["data"];
        assert!(data.is_object() || data.is_array(), "{tool}: {data}");
    }
    // A timeline of a session listed by the sessions tool.
    let sessions = client.call("sessions", json!({"sources": ["claude-code"]}));
    let first = &sessions["structuredContent"]["data"][0];
    let timeline = client.call(
        "timeline",
        json!({"sources": ["claude-code"], "source": first["source"], "id": first["id"]}),
    );
    assert_eq!(timeline["isError"], false, "{timeline}");
    // The call tree of the same session: the main agent as the root.
    let tree = client.call(
        "call_tree",
        json!({"sources": ["claude-code"], "source": first["source"], "id": first["id"]}),
    );
    assert_eq!(tree["isError"], false, "{tree}");
    let root = &tree["structuredContent"]["data"]["root"];
    assert_eq!(root["kind"], "main", "{tree}");
    let missing = client.call(
        "call_tree",
        json!({"source": first["source"], "id": "nope"}),
    );
    assert_eq!(missing["isError"], true, "{missing}");
}

#[test]
fn the_binary_answers_version_and_help() {
    let home = tempfile::tempdir().unwrap();
    for flag in ["--version", "--help"] {
        let out = agentlens_mcp(home.path()).arg(flag).output().unwrap();
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("agentlens-mcp"));
    }
}

/// The version of `Cargo.toml`, with the commit while it is the placeholder; a released one as it is.
fn expected_version() -> String {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    crate::build_version::version(env!("CARGO_PKG_VERSION"), &workspace)
}

#[test]
fn version_names_the_commit_of_a_source_build() {
    let home = tempfile::tempdir().unwrap();
    let out = agentlens_mcp(home.path())
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("agentlens-mcp {}\n", expected_version())
    );
}

#[test]
fn the_binary_carries_the_marker_of_the_command_line_tools() {
    // The desktop application recognizes an old copy in ~/.local/bin by it (without running it).
    let bin = Path::new(env!("CARGO_BIN_EXE_agentlens-mcp"));
    assert!(agentlens_core::cli_tools::has_marker(bin));
}

#[test]
fn announces_tools_prompts_and_resources() {
    let home = home();
    let mut client = Client::start(home.path());
    // The initialize result was checked by `start`; ask again through a fresh server to read it.
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "0"}
        }),
    );
    assert_eq!(
        init["result"]["serverInfo"]["version"],
        expected_version(),
        "{init}"
    );
    let caps = &init["result"]["capabilities"];
    assert!(caps["tools"].is_object(), "{init}");
    assert!(caps["prompts"].is_object(), "{init}");
    assert!(caps["resources"].is_object(), "{init}");
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("agentlens://glossary")
    );
    let instructions = init["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("prompt tips"), "{instructions}");
}

#[test]
fn the_tips_tool_caps_the_tips_and_the_prompt_names_the_tools_to_use() {
    let home = home();
    let mut client = Client::start(home.path());
    let result = client.call("tips", json!({"sources": ["claude-code"], "limit": 1}));
    assert_eq!(result["isError"], false, "{result}");
    let data = &result["structuredContent"]["data"];
    assert_eq!(data["threshold"], 0.005);
    assert!(data["tips"].as_array().unwrap().len() <= 1);

    let list = client.request("prompts/list", json!({}));
    let prompt = list["result"]["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "tips")
        .expect("tips prompt");
    assert!(
        prompt["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["name"] == "since")
    );
    let got = client.request(
        "prompts/get",
        json!({"name": "tips", "arguments": {"since": "4w"}}),
    );
    let text = got["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(text.contains("last 4w"), "{text}");
    for needle in [
        "Call `tips`",
        "`advice`",
        "`skills`",
        "`context`",
        "`timeline`",
        "`steps`",
        "`changed_at`",
        "`verdict`",
        "Do not change anything",
    ] {
        assert!(text.contains(needle), "{needle} missing in {text}");
    }
    let default = client.request("prompts/get", json!({"name": "tips"}));
    assert!(
        default["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("last 30d")
    );
}

#[test]
fn the_tips_tool_checks_a_change_with_changed_at() {
    let home = home();
    let mut client = Client::start(home.path());
    let result = client.call(
        "tips",
        json!({"sources": ["claude-code"], "changed_at": "2026-10-03", "until": "2026-10-05"}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let data = &result["structuredContent"]["data"];
    assert_eq!(data["windows"]["current"]["since"], "2026-10-03T00:00:00Z");
    assert!(data["checks"].is_array());
    assert!(data["new"].is_array());

    let result = client.call("tips", json!({"changed_at": "2999-01-01"}));
    assert_eq!(result["isError"], true, "{result}");
}

#[test]
fn the_optimize_prompt_tells_an_agent_how_to_analyze_a_skill_setup() {
    let home = home();
    let mut client = Client::start(home.path());
    let list = client.request("prompts/list", json!({}));
    let prompts = list["result"]["prompts"].as_array().expect("prompts");
    let prompt = prompts
        .iter()
        .find(|p| p["name"] == "optimize-skills")
        .expect("optimize-skills");
    assert!(!prompt["description"].as_str().unwrap().is_empty());
    assert!(
        prompt["arguments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["name"] == "since")
    );

    let got = client.request(
        "prompts/get",
        json!({"name": "optimize-skills", "arguments": {"since": "4w"}}),
    );
    let text = got["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert_eq!(got["result"]["messages"][0]["role"], "user");
    assert!(text.contains("last 4w"), "{text}");
    for needle in [
        "`advice`",
        "`trend`",
        "agentlens://glossary",
        "file_uses",
        "Do not change anything",
        "ranked by what each could have saved",
        "An `inferred` saving rests on an assumption",
        "working habits too",
        "`without`",
        "`skill:NAME`",
        "`mcp-server:NAME`",
        "is an estimate",
    ] {
        assert!(text.contains(needle), "{needle} missing in {text}");
    }
    // Without an argument it looks at the last 30 days.
    let default = client.request("prompts/get", json!({"name": "optimize-skills"}));
    assert!(
        default["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("last 30d")
    );
    let missing = client.request("prompts/get", json!({"name": "nothing"}));
    assert!(missing.get("error").is_some(), "{missing}");
}

#[test]
fn the_glossary_is_a_resource() {
    let home = home();
    let mut client = Client::start(home.path());
    let list = client.request("resources/list", json!({}));
    let resources = list["result"]["resources"].as_array().expect("resources");
    assert_eq!(resources.len(), 1);
    assert_eq!(resources[0]["uri"], "agentlens://glossary");
    assert_eq!(resources[0]["mimeType"], "text/markdown");

    let read = client.request("resources/read", json!({"uri": "agentlens://glossary"}));
    let text = read["result"]["contents"][0]["text"]
        .as_str()
        .expect("text");
    // The terms of the analyses an agent meets in the results.
    for term in [
        "### Carry",
        "### Baseline",
        "### File use",
        "### Measured and estimated",
    ] {
        assert!(text.contains(term), "{term} missing");
    }
    assert_eq!(read["result"]["contents"][0]["uri"], "agentlens://glossary");

    let unknown = client.request("resources/read", json!({"uri": "agentlens://nothing"}));
    assert!(unknown.get("error").is_some(), "{unknown}");
}

#[test]
fn the_trend_tool_compares_two_windows_and_reads_a_bad_against() {
    // The Claude Code session of the home ran on 2026-10-02 at 09:00.
    let home = home();
    let mut client = Client::start(home.path());
    let args = |against: &str| json!({"sources": ["claude-code"], "since": "2026-10-02", "until": "2026-10-03", "against": against});
    let ok = client.call("trend", args("2026-09-01..2026-09-02"));
    assert_eq!(ok["isError"], false, "{ok}");
    let data = &ok["structuredContent"]["data"];
    assert_eq!(data["windows"]["current"]["sessions"], 1, "{ok}");
    assert_eq!(data["windows"]["against"]["sessions"], 0);
    assert!(data["volume"]["requests"]["change"].is_null());
    assert!(data["volume"]["requests"]["after"].as_f64().unwrap() > 0.0);
    // The default is the window right before; no prompt or file content is in the result.
    let default = client.call(
        "trend",
        json!({"sources": ["claude-code"], "since": "2026-10-02", "until": "2026-10-03"}),
    );
    assert_eq!(default["isError"], false, "{default}");
    assert_eq!(
        default["structuredContent"]["data"]["windows"]["against"]["since"],
        "2026-10-01T00:00:00Z"
    );
    let text = default["structuredContent"].to_string();
    let fixture = fs::read_to_string(fixtures().join("claude_code/context.jsonl")).unwrap();
    for line in fixture.lines() {
        if let Some(prompt) = serde_json::from_str::<Value>(line)
            .ok()
            .and_then(|v| v["message"]["content"].as_str().map(str::to_owned))
            .filter(|p| p.len() > 8)
        {
            assert!(!text.contains(&prompt), "{prompt}");
        }
    }
    for bad in [
        "2026-09-01",
        "x..y",
        "2026-10-01..2026-10-05",
        "2026-09-02..2026-09-01",
    ] {
        let r = client.call("trend", args(bad));
        assert_eq!(r["isError"], true, "{bad}: {r}");
        assert!(
            r["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("against")
                || r["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("overlaps"),
            "{bad}: {r}"
        );
    }
}

#[test]
fn the_resources_tool_returns_the_report_of_the_core() {
    let home = home();
    // The default location of the platform, so that no variable is needed.
    let state = home.path().join(if cfg!(windows) {
        "AppData/Local/poimen-server"
    } else {
        ".local/state/poimen"
    });
    fs::create_dir_all(&state).unwrap();
    let ctx = agentlens_core::api::Context {
        env: agentlens_core::env::Env::for_home(home.path()),
        registry: agentlens_core::adapters::default_registry(),
    };
    let session = agentlens_core::api::sessions(&ctx, &Default::default())
        .unwrap()
        .data[0]
        .id
        .clone();
    fs::write(
        state.join("resources.jsonl"),
        format!(
            "{{\"v\":1,\"at_ms\":1790000000000,\"terminal_id\":\"t\",\"session_id\":\"{session}\",\
             \"memory_bytes\":4096,\"memory_kind\":\"rss\",\"cpu_percent\":50,\"processes\":[\
             {{\"command\":\"demo-build --demo-flag\",\"memory_bytes\":4096,\
             \"memory_kind\":\"rss\",\"cpu_percent\":40}}]}}\n"
        ),
    )
    .unwrap();

    let mut client = Client::start(home.path());
    let result = client.call("resources", json!({"by": "project"}));
    assert_eq!(result["isError"], false, "{result}");
    let expected = agentlens_core::api::resources(&ctx, &Default::default(), "project", 25)
        .unwrap()
        .data;
    assert_eq!(expected.sessions_with_data, 1);
    assert_eq!(
        result["structuredContent"]["data"],
        serde_json::to_value(&expected).unwrap()
    );
    // Grouped by session by default; the filters select the sessions.
    let one = client.call("resources", json!({"session": session, "top": 0}));
    let data = &one["structuredContent"]["data"];
    assert_eq!(data["rows"][0]["key"], session.as_str(), "{one}");
    assert_eq!(data["commands"][0]["command"], "demo-build");
    let bad = client.call("resources", json!({"by": "model"}));
    assert_eq!(bad["isError"], true, "{bad}");
}
