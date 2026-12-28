//! Costly MCP servers.

use crate::adapter::Period;
use crate::analyzers::advice::common::{TOP, finding, n, share};
use crate::analyzers::advice::types::{Finding, FindingKind, Item};
use crate::analyzers::advice::{Inputs, confidence_of};
use crate::analyzers::context::ContextReport;
use crate::analyzers::unused::{calls_server, norm};
use crate::model::{ContextKind, EventKind, SessionEvents, Source};
use crate::tokens::Tokens;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// What one MCP server costs in static context and how often its tools were called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServerUse {
    pub server: String,
    /// Instructions, tool listing and tool definitions, per request times requests. Measured only if
    /// the client reported every size.
    pub tokens: Tokens,
    /// The part of `tokens` in the (client, project) groups in which none of the server's tools was
    /// called: what enabling the server only where it is used would have saved.
    pub idle_tokens: Tokens,
    /// The main-agent requests that carried the server's context.
    pub requests: u64,
    /// Calls of the server's tools (`mcp__<server>__…`) in the period.
    pub calls: u64,
}

/// The MCP servers whose context the clients reported, with the calls of their tools. Servers that the
/// clients do not report (nothing in the context rows) are not listed. `context` is the report of the
/// same `sessions` and `period`.
pub fn mcp_servers(
    context: &ContextReport,
    sessions: &[SessionEvents],
    period: &Period,
) -> Vec<McpServerUse> {
    #[derive(Default)]
    struct Group {
        /// The most requests of any row: the rows of a group cover the same requests.
        requests: u64,
        tokens: Option<Tokens>,
    }
    #[derive(Default)]
    struct Found {
        /// Tool rows name the server the way its tools do; their owner is preferred, then the smaller one.
        name: Option<(bool, String)>,
        /// Per client and project: those are disjoint sets of requests.
        groups: BTreeMap<(Source, Option<PathBuf>), Group>,
    }
    let mut found: BTreeMap<String, Found> = BTreeMap::new();
    for r in context.rows.iter().filter(|r| {
        matches!(
            r.kind,
            ContextKind::ToolListing | ContextKind::ToolDefinition | ContextKind::McpInstructions
        )
    }) {
        // The context rows of client tools and of all tools together belong to no server.
        if matches!(r.owner.as_str(), "built-in" | "all tools") {
            continue;
        }
        let entry = found.entry(norm(&r.owner)).or_default();
        let candidate = (r.kind == ContextKind::McpInstructions, r.owner.clone());
        if entry.name.as_ref().is_none_or(|n| candidate < *n) {
            entry.name = Some(candidate);
        }
        let group = entry
            .groups
            .entry((r.source, r.project.clone()))
            .or_default();
        let tokens = group.tokens.get_or_insert(Tokens::measured(0));
        tokens.count += r.overhead_tokens.count;
        tokens.measured &= r.overhead_tokens.measured;
        group.requests = group.requests.max(r.requests);
    }
    let add = |a: Tokens, b: Tokens| Tokens {
        count: a.count + b.count,
        measured: a.measured && b.measured,
    };
    found
        .into_iter()
        .map(|(key, f)| {
            let in_group = |se: &SessionEvents, (source, project): &(Source, Option<PathBuf>)| {
                *source == se.session.source
                    && (project.is_none() || *project == se.session.project_dir)
            };
            let calls_in = |se: &SessionEvents| {
                se.events
                    .iter()
                    .filter(|e| {
                        matches!(&e.kind, EventKind::ToolCall(c) if calls_server(&c.name, &key))
                            && period.counts(&se.session, e)
                    })
                    .count() as u64
            };
            // Only calls in the sessions whose context was reported: the ratio compares like with like.
            let calls = sessions
                .iter()
                .filter(|se| f.groups.keys().any(|g| in_group(se, g)))
                .map(calls_in)
                .sum();
            let mut tokens = Tokens::measured(0);
            let mut idle_tokens = Tokens::measured(0);
            for (g, group) in &f.groups {
                let group_tokens = group.tokens.unwrap_or(Tokens::measured(0));
                tokens = add(tokens, group_tokens);
                let group_calls: u64 = sessions
                    .iter()
                    .filter(|se| in_group(se, g))
                    .map(calls_in)
                    .sum();
                if group_calls == 0 {
                    idle_tokens = add(idle_tokens, group_tokens);
                }
            }
            McpServerUse {
                server: f.name.map(|n| n.1).unwrap_or_default(),
                tokens,
                idle_tokens,
                requests: f.groups.values().map(|g| g.requests).sum(),
                calls,
            }
        })
        .collect()
}

/// MCP servers: static context against calls.
pub(super) fn add(input: &Inputs, findings: &mut Vec<(Finding, f64)>, mcp: &[McpServerUse]) {
    let total_tokens = input.total_tokens;
    let per_call = |m: &McpServerUse| m.tokens.count / m.calls.max(1);
    let mut servers: Vec<&McpServerUse> = mcp.iter().filter(|m| m.tokens.count > 0).collect();
    servers.sort_by(|a, b| {
        per_call(b)
            .cmp(&per_call(a))
            .then_with(|| a.server.cmp(&b.server))
    });
    if !servers.is_empty() {
        let items: Vec<Item> = servers
            .iter()
            .take(TOP)
            .map(|m| Item {
                name: m.server.clone(),
                tokens: m.tokens,
                requests: m.requests,
                detail: format!(
                    "{} tokens per request, {} in total; {} tool {}, {} tokens per call",
                    n(m.tokens.count.checked_div(m.requests).unwrap_or(0)),
                    n(m.tokens.count),
                    n(m.calls),
                    if m.calls == 1 { "call" } else { "calls" },
                    n(per_call(m))
                ),
                referenced_by: Vec::new(),
                session_id: None,
            })
            .collect();
        let total = Tokens {
            count: servers.iter().map(|m| m.tokens.count).sum(),
            measured: servers.iter().all(|m| m.tokens.measured),
        };
        let mut f = finding(
            FindingKind::CostlyMcpServers,
            servers.len(),
            items,
            Some(total),
        );
        f.share_of_total_tokens = share(total.count, total_tokens.count);
        if !total.measured {
            f.notes
                .push("The sizes are estimates where the client did not report them.".to_owned());
        }
        f.notes.push(
            "Only servers whose context the client reports are listed (Claude Code today). A server that is called a lot can be worth its context; the tokens per call show the ratio.".to_owned(),
        );
        let idle = Tokens {
            count: servers.iter().map(|m| m.idle_tokens.count).sum(),
            measured: servers.iter().all(|m| m.idle_tokens.measured),
        };
        let (impact, weight) = input.listing_impact(idle, confidence_of(idle));
        f.impact = impact;
        f.notes.push(
            "The saving is the context of each server in the clients and projects where none of its tools was called.".to_owned(),
        );
        input.unpriced_note(&mut f);
        findings.push((f, weight));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::advice::analyze;
    use crate::analyzers::advice::context_size::ContextSaving;
    use crate::analyzers::advice::test_support::{by_the_minute, from_event};
    use crate::analyzers::advice::test_support::{close, find, find_none, priced, report};

    use crate::analyzers::advice::test_support::with;
    use crate::analyzers::advice::types::Confidence;
    use crate::references::References;

    fn mcp_row(
        owner: &str,
        kind: ContextKind,
        requests: u64,
        overhead: u64,
        measured: bool,
    ) -> crate::analyzers::context::ContextRow {
        crate::analyzers::context::ContextRow {
            source: crate::model::Source::ClaudeCode,
            project: None,
            kind,
            owner: owner.into(),
            items: 1,
            bytes: 0,
            tokens: Tokens::estimated(0),
            requests,
            overhead_tokens: Tokens {
                count: overhead,
                measured,
            },
        }
    }

    fn calls(tool: &str, n: usize) -> SessionEvents {
        use crate::model::{Event, Session, Source, ToolCall, ToolStatus};
        SessionEvents {
            session: Session::new("s", Source::ClaudeCode),
            events: (0..n)
                .map(|_| Event {
                    agent_id: None,
                    at: None,
                    kind: EventKind::ToolCall(ToolCall {
                        name: tool.into(),
                        input_summary: None,
                        status: ToolStatus::Ok,
                        duration_ms: None,
                    }),
                })
                .collect(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn mcp_servers_are_ranked_by_static_context_per_call() {
        use crate::analyzers::context::ContextReport;
        let context = ContextReport {
            rows: vec![
                mcp_row(
                    "claude_ai_Claude_Docs",
                    ContextKind::ToolListing,
                    100,
                    1_000,
                    true,
                ),
                mcp_row(
                    "claude_ai_Claude_Docs",
                    ContextKind::ToolDefinition,
                    100,
                    3_000,
                    true,
                ),
                mcp_row(
                    "claude.ai Claude Docs",
                    ContextKind::McpInstructions,
                    100,
                    500,
                    false,
                ),
                mcp_row("busy", ContextKind::ToolListing, 100, 6_000, true),
                mcp_row("built-in", ContextKind::ToolListing, 100, 99_999, true),
                mcp_row("all tools", ContextKind::ToolDefinition, 100, 99_999, true),
            ],
            ..ContextReport::default()
        };
        let sessions = [
            calls("mcp__claude_ai_Claude_Docs__read", 2),
            calls("mcp__busy__run", 60),
            calls("Read", 5),
        ];
        let servers = mcp_servers(&context, &sessions, &Period::default());
        assert_eq!(servers.len(), 2, "built-in and all tools are no servers");
        let docs = servers
            .iter()
            .find(|m| m.server == "claude_ai_Claude_Docs")
            .unwrap();
        assert_eq!(
            (docs.tokens.count, docs.calls, docs.requests),
            (4_500, 2, 100)
        );
        assert!(!docs.tokens.measured, "one row was estimated");

        let mut r = report(vec![]);
        r.totals.tokens = 100_000;
        let a = with(&r, &References::new(), &servers);
        let f = find(&a, FindingKind::CostlyMcpServers);
        assert_eq!(f.count, 2);
        // 4,500 / 2 = 2,250 per call; 6,000 / 60 = 100 per call.
        assert_eq!(f.items[0].name, "claude_ai_Claude_Docs");
        assert!(
            f.items[0]
                .detail
                .contains("2 tool calls, 2,250 tokens per call"),
            "{}",
            f.items[0].detail
        );
        assert_eq!(
            f.items[1].name, "busy",
            "a busy server is listed, with its ratio"
        );
        assert_eq!(f.total, Some(Tokens::estimated(10_500)));
        assert_eq!(f.share_of_total_tokens, Some(0.105));
        assert!(f.action.contains("only in the projects that need it"));
    }

    #[test]
    fn a_server_without_calls_costs_all_of_its_context_per_call() {
        let unused = McpServerUse {
            server: "idle".into(),
            tokens: Tokens::measured(700),
            idle_tokens: Tokens::measured(700),
            requests: 7,
            calls: 0,
        };
        let busy = McpServerUse {
            server: "busy".into(),
            tokens: Tokens::measured(800),
            idle_tokens: Tokens::measured(0),
            requests: 8,
            calls: 4,
        };
        let a = with(&report(vec![]), &References::new(), &[busy, unused]);
        let f = find(&a, FindingKind::CostlyMcpServers);
        assert_eq!(f.items[0].name, "idle");
        assert!(
            f.items[0]
                .detail
                .contains("0 tool calls, 700 tokens per call")
        );
        assert!(f.items[1].detail.contains("4 tool calls"));
        assert!(f.total.unwrap().measured);
        assert!(find_none(
            &analyze(&report(vec![])),
            FindingKind::CostlyMcpServers
        ));
    }

    #[test]
    fn requests_add_up_over_clients_and_projects_and_calls_stay_in_those_sessions() {
        use crate::analyzers::context::ContextReport;
        use crate::model::Session;
        let mut a = mcp_row("srv", ContextKind::ToolListing, 40, 400, true);
        a.project = Some("/work/a".into());
        let mut b = mcp_row("srv", ContextKind::ToolListing, 60, 600, true);
        b.project = Some("/work/b".into());
        let mut b_def = mcp_row("srv", ContextKind::ToolDefinition, 50, 500, true);
        b_def.project = Some("/work/b".into());
        let context = ContextReport {
            rows: vec![a, b, b_def],
            ..ContextReport::default()
        };
        let call = |source: Source, project: &str| {
            let mut c = calls("mcp__srv__run", 1);
            c.session = Session::new("x", source);
            c.session.project_dir = Some(project.into());
            c
        };
        let sessions = [
            call(Source::ClaudeCode, "/work/a"),
            call(Source::ClaudeCode, "/work/b"),
            call(Source::ClaudeCode, "/work/other"),
            call(Source::OpenCode, "/work/a"),
        ];
        let servers = mcp_servers(&context, &sessions, &Period::default());
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].tokens.count, 1_500);
        assert_eq!(servers[0].requests, 100, "40 in a, the larger 60 in b");
        assert_eq!(
            servers[0].calls, 2,
            "other projects and clients do not count"
        );
    }

    #[test]
    fn the_name_of_a_server_does_not_depend_on_the_row_order() {
        use crate::analyzers::context::ContextReport;
        let rows = vec![
            mcp_row("claude.ai Docs", ContextKind::McpInstructions, 1, 10, true),
            mcp_row("claude_ai_Docs", ContextKind::ToolListing, 1, 10, true),
        ];
        let forward = mcp_servers(
            &ContextReport {
                rows: rows.clone(),
                ..ContextReport::default()
            },
            &[],
            &Period::default(),
        );
        let backward = mcp_servers(
            &ContextReport {
                rows: rows.into_iter().rev().collect(),
                ..ContextReport::default()
            },
            &[],
            &Period::default(),
        );
        assert_eq!(forward[0].server, "claude_ai_Docs");
        assert_eq!(forward, backward);
    }

    #[test]
    fn servers_with_the_same_cost_per_call_are_ordered_by_name() {
        let server = |name: &str| McpServerUse {
            server: name.into(),
            tokens: Tokens::measured(100),
            idle_tokens: Tokens::measured(0),
            requests: 1,
            calls: 1,
        };
        let a = with(
            &report(vec![]),
            &References::new(),
            &[server("zeta"), server("alpha")],
        );
        let names: Vec<&str> = find(&a, FindingKind::CostlyMcpServers)
            .items
            .iter()
            .map(|i| i.name.as_str())
            .collect();
        assert_eq!(names, ["alpha", "zeta"]);
    }

    #[test]
    fn mcp_servers_save_their_context_where_they_were_not_called() {
        use crate::analyzers::context::ContextReport;
        use crate::model::Session;
        let mut a = mcp_row("srv", ContextKind::ToolListing, 40, 400, true);
        a.project = Some("/work/a".into());
        let mut b = mcp_row("srv", ContextKind::ToolListing, 60, 600, true);
        b.project = Some("/work/b".into());
        let mut b_def = mcp_row("srv", ContextKind::ToolDefinition, 60, 900, false);
        b_def.project = Some("/work/b".into());
        let context = ContextReport {
            rows: vec![a, b, b_def],
            ..ContextReport::default()
        };
        let mut called = calls("mcp__srv__run", 3);
        called.session = Session::new("x", Source::ClaudeCode);
        called.session.project_dir = Some("/work/a".into());
        let servers = mcp_servers(&context, &[called], &Period::default());
        assert_eq!(servers[0].tokens.count, 1_900);
        assert_eq!(servers[0].calls, 3);
        assert_eq!(
            servers[0].idle_tokens,
            Tokens::estimated(1_500),
            "called in a, idle in b: only b saves"
        );

        let f = priced(&report(vec![]), &servers, &ContextSaving::default());
        let f = find(&f, FindingKind::CostlyMcpServers);
        assert_eq!(f.impact.saving, Tokens::estimated(1_500));
        assert_eq!(f.impact.confidence, Confidence::Estimated);
        assert!(close(f.impact.saving_usd, 0.00075));
    }

    #[test]
    fn a_server_called_everywhere_saves_nothing() {
        let busy = McpServerUse {
            server: "busy".into(),
            tokens: Tokens::measured(800),
            idle_tokens: Tokens::measured(0),
            requests: 8,
            calls: 4,
        };
        let a = priced(&report(vec![]), &[busy], &ContextSaving::default());
        let f = find(&a, FindingKind::CostlyMcpServers);
        assert_eq!(f.impact.saving, Tokens::measured(0));
        assert_eq!(f.impact.confidence, Confidence::Measured);
    }

    #[test]
    fn calls_before_the_period_do_not_make_a_server_used() {
        let context = crate::analyzers::context::ContextReport {
            rows: vec![mcp_row("srv", ContextKind::ToolListing, 10, 500, true)],
            ..Default::default()
        };
        let se = [by_the_minute(calls("mcp__srv__a", 3))];
        let of = |i| mcp_servers(&context, &se, &from_event(i)).remove(0);
        assert_eq!((of(2).calls, of(2).idle_tokens.count), (1, 0));
        assert_eq!((of(3).calls, of(3).idle_tokens.count), (0, 500));
    }
}
