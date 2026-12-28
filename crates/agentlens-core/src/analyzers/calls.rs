//! The call tree of one session: the main agent as the root, every agent run under the run that
//! started it, forked skills named by their skill.
//!
//! Under each agent the tree also holds detail nodes (skill loads, compactions, runs of the same
//! tool), in the order they happened and between its child runs. They carry no requests and no cost.
//!
//! Only names, sizes, counts, durations and timestamps appear: never the description of a run, the
//! `tool_use` that started it, a prompt or file content.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::adapter::Period;
use crate::analyzers::efficiency::{MAIN_ROLE, role_of, run_infos};
use crate::model::{EventKind, SessionEvents, SkillTrigger, Source, ToolStatus, Usage};
use crate::prices::PriceTable;

/// Above this many nodes the tree is thinned: every agent, forked-skill and compaction node stays,
/// neighboring detail nodes of an agent are merged.
pub const MAX_NODES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NodeKind {
    /// The session's own agent.
    Main,
    Agent,
    /// A run with a skill `name`.
    ForkedSkill,
    /// A skill load of the agent (`name`, `trigger`, `tokens_estimated`).
    SkillLoad,
    /// A compaction of the context.
    Compaction,
    /// A run of consecutive calls of one tool (`name`, `count`, `failed`, `duration_ms`).
    ToolCalls,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallNode {
    /// `None` for the main agent.
    pub agent_id: Option<String>,
    pub kind: NodeKind,
    /// The key of the efficiency roles table.
    pub role: String,
    pub agent_type: Option<String>,
    /// 1 for a run the main agent called; `None` if the client does not say.
    pub depth: Option<u32>,
    pub model: Option<String>,
    pub started_at: Option<Timestamp>,
    /// `None` without an end.
    pub duration_ms: Option<u64>,
    /// `false` if the caller of the run is unknown and the run hangs under the main agent.
    pub linked: bool,
    /// Requests of this run only (for the root: the requests without a run).
    pub requests: u64,
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    /// `true` if every request of the node was measured (also with no request).
    pub measured: bool,
    /// Cost reported by the client.
    pub usd_measured: f64,
    /// Cost computed from the price table.
    pub usd_estimated: f64,
    /// Requests no price is known for.
    pub unpriced_requests: u64,
    /// Detail nodes: the tool or skill name; `None` on a merged summary node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Detail nodes: the number of calls or loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    /// `tool-calls`: the calls that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<u64>,
    /// `skill-load`: how the skill was started; `None` on a merged node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<SkillTrigger>,
    /// `skill-load`: the estimated tokens of the loaded content (never measured).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_estimated: Option<u64>,
    pub children: Vec<CallNode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallTree {
    pub source: Source,
    pub session: String,
    /// The number of nodes before thinning, if the tree was thinned.
    pub thinned_from: Option<u64>,
    pub root: CallNode,
}

struct Run<'a> {
    id: &'a str,
    parent: Option<&'a str>,
    depth: Option<u32>,
    model: Option<&'a str>,
    started_at: Option<Timestamp>,
    ended_at: Option<Timestamp>,
}

fn node(
    agent_id: Option<&str>,
    kind: NodeKind,
    role: String,
    usages: &[&Usage],
    se: &SessionEvents,
    prices: &PriceTable,
) -> CallNode {
    let mut n = CallNode {
        agent_id: agent_id.map(str::to_owned),
        kind,
        role,
        agent_type: None,
        depth: None,
        model: None,
        started_at: None,
        duration_ms: None,
        linked: true,
        requests: usages.len() as u64,
        input: 0,
        cache_read: 0,
        cache_write: 0,
        output: 0,
        measured: true,
        usd_measured: 0.0,
        usd_estimated: 0.0,
        unpriced_requests: 0,
        name: None,
        count: None,
        failed: None,
        trigger: None,
        tokens_estimated: None,
        children: Vec::new(),
    };
    for u in usages {
        n.input += u.input;
        n.cache_read += u.cache_read;
        n.cache_write += u.cache_write;
        n.output += u.output;
        n.measured &= u.measured;
        if n.model.is_none() {
            n.model = u.model.clone();
        }
        let mut priced = (*u).clone();
        if priced.model.is_none() {
            priced.model = se.session.model.clone();
        }
        match prices.cost(&priced) {
            Some(c) if c.measured => n.usd_measured += c.usd,
            Some(c) => n.usd_estimated += c.usd,
            None => n.unpriced_requests += 1,
        }
    }
    n
}

/// The call tree of one session.
pub fn call_tree(se: &SessionEvents, prices: &PriceTable) -> CallTree {
    tree(se, &Period::default(), prices).0
}

/// The call tree with the requests of `period` only, and the runs that do not count in it: those
/// without a request in the period, unless they made none at all and started in it. Events at or
/// after its end are not read.
fn tree(se: &SessionEvents, period: &Period, prices: &PriceTable) -> (CallTree, BTreeSet<String>) {
    let infos = run_infos(se);
    let mut runs: BTreeMap<&str, Run> = BTreeMap::new();
    let mut by_run: BTreeMap<Option<&str>, Vec<&Usage>> = BTreeMap::new();
    let mut made_requests: BTreeSet<&str> = BTreeSet::new();
    let mut started: BTreeSet<&str> = BTreeSet::new();
    for e in &se.events {
        if !period.reads(&se.session, e) {
            continue;
        }
        match &e.kind {
            EventKind::AgentRun {
                agent_id,
                parent_agent_id,
                model,
                depth,
                started_at,
                ended_at,
                ..
            } => {
                if period.counts(&se.session, e) {
                    started.insert(agent_id);
                }
                runs.entry(agent_id).or_insert(Run {
                    id: agent_id,
                    parent: parent_agent_id.as_deref(),
                    depth: *depth,
                    model: model.as_deref(),
                    started_at: Some(*started_at),
                    ended_at: *ended_at,
                });
            }
            EventKind::Usage(u) => {
                let id = u.agent.as_ref().and_then(|a| a.agent_id.as_deref());
                let of_run = by_run.entry(id).or_default();
                made_requests.extend(id);
                if period.counts(&se.session, e) {
                    of_run.push(u);
                }
            }
            _ => {}
        }
    }
    // Requests may name a run that has no event of its own: still a node, with an unknown caller.
    for id in by_run.keys().flatten() {
        runs.entry(id).or_insert(Run {
            id,
            parent: None,
            depth: None,
            model: None,
            started_at: None,
            ended_at: None,
        });
    }

    let uncounted: BTreeSet<String> = runs
        .keys()
        .filter(|id| {
            by_run.get(&Some(**id)).is_none_or(Vec::is_empty)
                && (made_requests.contains(**id) || !started.contains(**id))
        })
        .map(|id| (*id).to_owned())
        .collect();

    // The parent of every run; an unknown caller, one outside the session or a cycle means the
    // main agent and `linked: false`.
    let known = |p: &str| runs.contains_key(p);
    let mut parent_of: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    for r in runs.values() {
        let p = r.parent.filter(|p| *p != r.id && known(p));
        parent_of.insert(r.id, p);
    }
    for id in runs.keys().copied().collect::<Vec<_>>() {
        let mut seen = BTreeSet::from([id]);
        let mut cur = parent_of[id];
        while let Some(p) = cur {
            if !seen.insert(p) {
                parent_of.insert(id, None);
                break;
            }
            cur = parent_of[p];
        }
    }

    let mut nodes: BTreeMap<&str, CallNode> = BTreeMap::new();
    for r in runs.values() {
        let info = &infos[r.id];
        let (role, _) = role_of(info);
        let kind = if info.name.is_some() {
            NodeKind::ForkedSkill
        } else {
            NodeKind::Agent
        };
        let usages = by_run.get(&Some(r.id)).map(Vec::as_slice).unwrap_or(&[]);
        let mut n = node(Some(r.id), kind, role, usages, se, prices);
        n.agent_type = info
            .agent_type
            .clone()
            .or_else(|| info.request_agent_type.clone());
        n.depth = r.depth;
        if let Some(m) = r.model {
            n.model = Some(m.to_owned());
        }
        n.started_at = r.started_at;
        n.duration_ms = match (r.started_at, r.ended_at) {
            (Some(s), Some(e)) => Some((e.as_millisecond() - s.as_millisecond()).max(0) as u64),
            _ => None,
        };
        n.linked = parent_of[r.id].is_some() || (r.parent.is_none() && r.depth.is_some());
        nodes.insert(r.id, n);
    }

    let mut root = node(
        None,
        NodeKind::Main,
        MAIN_ROLE.into(),
        by_run.get(&None).map(Vec::as_slice).unwrap_or(&[]),
        se,
        prices,
    );
    root.model = se.session.model.clone().or(root.model);
    root.started_at = se.session.started_at;

    // Children bottom-up: deepest chains first, so that a node is complete before its parent takes it.
    let mut order: Vec<&str> = nodes.keys().copied().collect();
    let chain = |start: &str| -> usize {
        let mut n = 0;
        let mut cur = parent_of[start];
        while let Some(p) = cur {
            cur = parent_of[p];
            n += 1;
        }
        n
    };
    order.sort_by_key(|id| std::cmp::Reverse(chain(id)));
    for id in order {
        let n = nodes.remove(id).expect("each run once");
        match parent_of[id] {
            Some(p) => nodes
                .get_mut(p)
                .expect("parent still present")
                .children
                .push(n),
            None => root.children.push(n),
        }
    }
    sort(&mut root);

    // Detail events by the run they belong to; an unknown run means the main agent.
    let mut details: BTreeMap<Option<String>, Vec<Detail>> = BTreeMap::new();
    let mut last_at = None;
    for e in &se.events {
        last_at = e.at.or(last_at);
        let item = match &e.kind {
            EventKind::SkillInvoked(s) => {
                let mut n = detail(NodeKind::SkillLoad, e.at, se);
                n.name = Some(s.name.clone());
                n.count = Some(1);
                n.trigger = Some(s.trigger);
                n.tokens_estimated = s.content_tokens;
                n
            }
            EventKind::Compaction => detail(NodeKind::Compaction, e.at, se),
            EventKind::ToolCall(c) => {
                let mut n = detail(NodeKind::ToolCalls, e.at, se);
                n.name = Some(c.name.clone());
                n.count = Some(1);
                n.failed = Some(u64::from(c.status == ToolStatus::Error));
                n.duration_ms = c.duration_ms;
                n
            }
            _ => continue,
        };
        let run = e.agent_id.as_deref().filter(|id| runs.contains_key(id));
        details
            .entry(run.map(str::to_owned))
            .or_default()
            .push(Detail {
                key: e.at.or(last_at),
                node: item,
            });
    }
    weave(&mut root, &mut details);
    let total = count_nodes(&root);
    let thinned_from = (total > MAX_NODES).then(|| {
        thin(&mut root, false);
        if count_nodes(&root) > MAX_NODES {
            thin(&mut root, true);
        }
        total as u64
    });
    let tree = CallTree {
        source: se.session.source,
        session: se.session.id.clone(),
        thinned_from,
        root,
    };
    (tree, uncounted)
}

struct Detail {
    /// When it happened (the last known time before it, if the event has none).
    key: Option<Timestamp>,
    node: CallNode,
}

/// An empty detail node: no requests, no cost.
fn detail(kind: NodeKind, at: Option<Timestamp>, se: &SessionEvents) -> CallNode {
    let mut n = node(None, kind, String::new(), &[], se, &PriceTable::default());
    n.started_at = at;
    n
}

/// Puts the detail nodes of every agent between its child runs, in the order they happened, and
/// folds consecutive calls of one tool into one node.
fn weave(n: &mut CallNode, details: &mut BTreeMap<Option<String>, Vec<Detail>>) {
    n.children.iter_mut().for_each(|c| weave(c, details));
    let mut mine = details.remove(&n.agent_id).unwrap_or_default().into_iter();
    let mut next = mine.next();
    let mut out: Vec<CallNode> = Vec::new();
    let mut push = |c: CallNode| {
        if let (Some(last), NodeKind::ToolCalls) = (out.last_mut(), c.kind)
            && last.kind == NodeKind::ToolCalls
            && last.name == c.name
        {
            last.count = last.count.zip(c.count).map(|(a, b)| a + b);
            last.failed = last.failed.zip(c.failed).map(|(a, b)| a + b);
            last.duration_ms = sum_known(last.duration_ms, c.duration_ms);
            return;
        }
        out.push(c);
    };
    for run in std::mem::take(&mut n.children) {
        while let Some(d) = next.take_if(|d| match (d.key, run.started_at) {
            (Some(k), Some(s)) => k <= s,
            (_, None) => true,
            (None, Some(_)) => true,
        }) {
            push(d.node);
            next = mine.next();
        }
        push(run);
    }
    while let Some(d) = next.take() {
        push(d.node);
        next = mine.next();
    }
    n.children = out;
}

fn sum_known(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    }
}

fn count_nodes(n: &CallNode) -> usize {
    1 + n.children.iter().map(count_nodes).sum::<usize>()
}

/// An agent or forked-skill run (not a detail node).
fn is_run(n: &CallNode) -> bool {
    matches!(n.kind, NodeKind::Agent | NodeKind::ForkedSkill)
}

fn is_detail(n: &CallNode) -> bool {
    matches!(n.kind, NodeKind::SkillLoad | NodeKind::ToolCalls)
}

fn merge_into(into: &mut CallNode, n: CallNode) {
    into.name = None;
    into.trigger = None;
    into.count = into.count.zip(n.count).map(|(a, b)| a + b);
    into.failed = match (into.failed, n.failed) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
    };
    into.tokens_estimated = sum_known(into.tokens_estimated, n.tokens_estimated);
    into.duration_ms = sum_known(into.duration_ms, n.duration_ms);
}

/// Merges detail nodes of an agent. First pass: neighbors of one kind. Second pass (`all`): every
/// detail node of the agent of one kind, wherever it sits. Agents, forked skills and compactions stay.
fn thin(n: &mut CallNode, all: bool) {
    n.children.iter_mut().for_each(|c| thin(c, all));
    let mut out: Vec<CallNode> = Vec::new();
    for c in std::mem::take(&mut n.children) {
        let target = if is_detail(&c) {
            if all {
                out.iter_mut().find(|o| o.kind == c.kind)
            } else {
                out.last_mut().filter(|o| o.kind == c.kind)
            }
        } else {
            None
        };
        match target {
            Some(t) => merge_into(t, c),
            None => out.push(c),
        }
    }
    n.children = out;
}

/// A node of the aggregated call graph: the main agent or a role.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    /// `main` or the key of the efficiency roles table.
    pub role: String,
    pub kind: NodeKind,
    /// Runs of this role started over the period (0 for the main agent).
    pub runs: u64,
}

/// "Started": the runs of role `to` that a run of role `from` (or the main agent) started.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallEdge {
    pub from: String,
    pub to: String,
    /// `false` if the caller of the runs is unknown: the edge then leaves the main agent.
    pub linked: bool,
    pub runs: u64,
    /// Sessions the edge occurred in.
    pub sessions: u64,
    /// Requests of the started runs (their own, not those of their callees).
    pub requests: u64,
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    /// `true` if every request was measured.
    pub measured: bool,
    pub usd_measured: f64,
    pub usd_estimated: f64,
    pub unpriced_requests: u64,
}

/// The call graph over a period: roles as nodes, "started" edges between them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CallGraph {
    pub nodes: Vec<GraphNode>,
    /// Sorted by cost, then by runs.
    pub edges: Vec<CallEdge>,
}

/// Aggregates the call trees of the sessions into one graph.
pub fn call_graph(sessions: &[SessionEvents], prices: &PriceTable) -> CallGraph {
    call_graph_in(sessions, &Period::default(), prices)
}

/// [`call_graph`] of the runs that count in `period`, with the requests made in it. A role that only
/// started runs which count is a node with the runs it has in the period, possibly none.
pub fn call_graph_in(
    sessions: &[SessionEvents],
    period: &Period,
    prices: &PriceTable,
) -> CallGraph {
    type Key = (String, String, bool);
    let mut edges: BTreeMap<Key, CallEdge> = BTreeMap::new();
    let mut kinds: BTreeMap<String, (NodeKind, u64)> = BTreeMap::new();

    fn walk(
        p: &CallNode,
        uncounted: &BTreeSet<String>,
        edges: &mut BTreeMap<Key, CallEdge>,
        kinds: &mut BTreeMap<String, (NodeKind, u64)>,
        seen: &mut BTreeSet<Key>,
    ) {
        for c in p.children.iter().filter(|c| is_run(c)) {
            if c.agent_id.as_ref().is_some_and(|id| uncounted.contains(id)) {
                walk(c, uncounted, edges, kinds, seen);
                continue;
            }
            kinds.entry(c.role.clone()).or_insert((c.kind, 0)).1 += 1;
            if is_run(p) {
                kinds.entry(p.role.clone()).or_insert((p.kind, 0));
            }
            let key = (p.role.clone(), c.role.clone(), c.linked);
            let e = edges.entry(key.clone()).or_insert_with(|| CallEdge {
                from: key.0.clone(),
                to: key.1.clone(),
                linked: key.2,
                runs: 0,
                sessions: 0,
                requests: 0,
                input: 0,
                cache_read: 0,
                cache_write: 0,
                output: 0,
                measured: true,
                usd_measured: 0.0,
                usd_estimated: 0.0,
                unpriced_requests: 0,
            });
            if seen.insert(key) {
                e.sessions += 1;
            }
            e.runs += 1;
            e.requests += c.requests;
            e.input += c.input;
            e.cache_read += c.cache_read;
            e.cache_write += c.cache_write;
            e.output += c.output;
            e.measured &= c.measured;
            e.usd_measured += c.usd_measured;
            e.usd_estimated += c.usd_estimated;
            e.unpriced_requests += c.unpriced_requests;
            walk(c, uncounted, edges, kinds, seen);
        }
    }

    for se in sessions {
        let (tree, uncounted) = tree(se, period, prices);
        walk(
            &tree.root,
            &uncounted,
            &mut edges,
            &mut kinds,
            &mut BTreeSet::new(),
        );
    }
    let mut edges: Vec<CallEdge> = edges.into_values().collect();
    let cost = |e: &CallEdge| e.usd_measured + e.usd_estimated;
    edges.sort_by(|a, b| {
        cost(b)
            .total_cmp(&cost(a))
            .then(b.runs.cmp(&a.runs))
            .then_with(|| (&a.from, &a.to, !a.linked).cmp(&(&b.from, &b.to, !b.linked)))
    });
    let mut nodes = Vec::new();
    if !edges.is_empty() {
        nodes.push(GraphNode {
            role: MAIN_ROLE.into(),
            kind: NodeKind::Main,
            runs: 0,
        });
    }
    nodes.extend(
        kinds
            .into_iter()
            .map(|(role, (kind, runs))| GraphNode { role, kind, runs }),
    );
    CallGraph { nodes, edges }
}

/// Siblings in the order of their start; a run without a start goes last.
fn sort(n: &mut CallNode) {
    n.children.sort_by(|a, b| {
        (a.started_at.is_none(), a.started_at, &a.agent_id).cmp(&(
            b.started_at.is_none(),
            b.started_at,
            &b.agent_id,
        ))
    });
    n.children.iter_mut().for_each(sort);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AgentInfo, Session, SkillInvoked};

    fn run(
        id: &str,
        parent: Option<&str>,
        depth: Option<u32>,
        at: &str,
        name: Option<&str>,
    ) -> EventKind {
        EventKind::AgentRun {
            agent_id: id.into(),
            parent_agent_id: parent.map(Into::into),
            tool_use_id: Some("toolu_secret".into()),
            agent_type: Some("general-purpose".into()),
            name: name.map(Into::into),
            description: Some("never shown".into()),
            model: None,
            depth,
            started_at: at.parse().unwrap(),
            ended_at: None,
        }
    }

    fn request(agent: Option<&str>, input: u64, measured: bool, cost: Option<f64>) -> EventKind {
        EventKind::Usage(Usage {
            model: Some("claude-sonnet-5-5".into()),
            input,
            output: 1,
            cost_usd: cost,
            measured,
            agent: agent.map(|a| AgentInfo {
                agent_id: Some(a.into()),
                ..Default::default()
            }),
            ..Usage::default()
        })
    }

    fn tree(kinds: Vec<EventKind>) -> CallTree {
        let mut se = SessionEvents::new(Session::new("s", Source::ClaudeCode));
        for k in kinds {
            se.push(None, k);
        }
        call_tree(&se, &PriceTable::bundled())
    }

    #[test]
    fn a_session_without_runs_is_the_root_only() {
        let t = tree(vec![request(None, 5, true, Some(0.5))]);
        assert_eq!(t.root.kind, NodeKind::Main);
        assert_eq!(t.root.role, "main");
        assert!(t.root.children.is_empty());
        assert_eq!((t.root.requests, t.root.input), (1, 5));
        assert_eq!((t.root.usd_measured, t.root.usd_estimated), (0.5, 0.0));
    }

    #[test]
    fn runs_hang_under_their_parent_in_start_order() {
        let t = tree(vec![
            run("late", None, Some(1), "2026-10-01T12:05:00Z", None),
            run(
                "early",
                None,
                Some(1),
                "2026-10-01T12:01:00Z",
                Some("review"),
            ),
            run(
                "child",
                Some("early"),
                Some(2),
                "2026-10-01T12:02:00Z",
                None,
            ),
            request(Some("child"), 7, false, None),
            request(None, 1, true, None),
        ]);
        let ids: Vec<_> = t
            .root
            .children
            .iter()
            .map(|c| c.agent_id.clone().unwrap())
            .collect();
        assert_eq!(ids, ["early", "late"]);
        let early = &t.root.children[0];
        assert_eq!(
            (early.kind, early.role.as_str()),
            (NodeKind::ForkedSkill, "review")
        );
        assert_eq!(early.children.len(), 1);
        let child = &early.children[0];
        assert_eq!((child.requests, child.input, child.measured), (1, 7, false));
        assert!(child.usd_estimated > 0.0);
        assert!(child.linked && early.linked);
        assert_eq!(t.root.requests, 1);
    }

    #[test]
    fn an_unknown_caller_hangs_under_the_main_agent_unlinked() {
        let t = tree(vec![
            run("a", None, None, "2026-10-01T12:00:00Z", None),
            run("b", Some("missing"), Some(2), "2026-10-01T12:01:00Z", None),
            run("c", Some("d"), Some(2), "2026-10-01T12:02:00Z", None),
            run("d", Some("c"), Some(2), "2026-10-01T12:03:00Z", None),
            request(Some("orphan"), 3, true, None),
        ]);
        // The cycle c -> d -> c is cut at c; d stays under c.
        assert_eq!(t.root.children.len(), 4);
        let d = &t
            .root
            .children
            .iter()
            .find(|c| c.agent_id.as_deref() == Some("c"))
            .unwrap()
            .children;
        assert_eq!(d.len(), 1);
        for c in t.root.children.iter() {
            assert!(!c.linked, "{c:?}");
        }
        let orphan = t
            .root
            .children
            .iter()
            .find(|c| c.agent_id.as_deref() == Some("orphan"))
            .unwrap();
        assert_eq!(orphan.input, 3);
    }

    #[test]
    fn the_duration_is_none_without_an_end() {
        let t = tree(vec![run("a", None, Some(1), "2026-10-01T12:00:00Z", None)]);
        assert_eq!(t.root.children[0].duration_ms, None);
    }

    fn call(name: &str, ok: bool, ms: Option<u64>) -> EventKind {
        EventKind::ToolCall(crate::model::ToolCall {
            name: name.into(),
            input_summary: Some("never shown".into()),
            status: if ok {
                ToolStatus::Ok
            } else {
                ToolStatus::Error
            },
            duration_ms: ms,
        })
    }

    fn tree_in(events: Vec<(Option<&str>, EventKind)>) -> CallTree {
        let mut se = SessionEvents::new(Session::new("s", Source::ClaudeCode));
        for (agent, k) in events {
            se.push_in(None, k, agent.map(Into::into));
        }
        call_tree(&se, &PriceTable::bundled())
    }

    fn shape(n: &CallNode) -> Vec<String> {
        n.children
            .iter()
            .map(|c| match c.kind {
                NodeKind::ToolCalls => {
                    format!("{}x{}", c.name.as_deref().unwrap_or("*"), c.count.unwrap())
                }
                NodeKind::SkillLoad => format!("skill:{}", c.name.as_deref().unwrap_or("*")),
                NodeKind::Compaction => "compaction".into(),
                _ => format!("run:{}", c.agent_id.as_deref().unwrap()),
            })
            .collect()
    }

    #[test]
    fn consecutive_calls_of_one_tool_are_one_node_and_another_tool_ends_it() {
        let t = tree_in(vec![
            (None, call("Read", true, Some(5))),
            (None, call("Read", false, None)),
            (None, call("Read", true, Some(7))),
            (None, call("Bash", true, None)),
            (None, call("Read", true, None)),
            (Some("a"), call("Grep", true, None)),
            (None, EventKind::Compaction),
            (None, call("Read", true, None)),
        ]);
        assert_eq!(
            shape(&t.root),
            [
                "Readx3",
                "Bashx1",
                "Readx1",
                "Grepx1",
                "compaction",
                "Readx1"
            ]
        );
        let first = &t.root.children[0];
        assert_eq!((first.failed, first.duration_ms), (Some(1), Some(12)));
        assert_eq!((first.requests, first.usd_estimated), (0, 0.0));
        // `a` has no run event: its call is shown under the main agent.
        assert_eq!(t.thinned_from, None);
    }

    #[test]
    fn details_sit_under_their_agent_between_child_runs() {
        let mut se = SessionEvents::new(Session::new("s", Source::ClaudeCode));
        let at = |s: &str| Some(s.parse::<Timestamp>().unwrap());
        se.push(at("2026-10-01T12:00:00Z"), call("Read", true, None));
        se.push(
            at("2026-10-01T12:01:00Z"),
            run("a", None, Some(1), "2026-10-01T12:01:00Z", None),
        );
        se.push_in(
            at("2026-10-01T12:02:00Z"),
            call("Grep", true, None),
            Some("a".into()),
        );
        let mut skill = SkillInvoked::new("review", SkillTrigger::Model);
        skill.content_tokens = Some(40);
        se.push_in(
            at("2026-10-01T12:03:00Z"),
            EventKind::SkillInvoked(skill),
            Some("a".into()),
        );
        se.push(at("2026-10-01T12:04:00Z"), call("Read", true, None));
        let t = call_tree(&se, &PriceTable::bundled());
        assert_eq!(shape(&t.root), ["Readx1", "run:a", "Readx1"]);
        let a = &t.root.children[1];
        assert_eq!(shape(a), ["Grepx1", "skill:review"]);
        let load = &a.children[1];
        assert_eq!(
            (load.trigger, load.tokens_estimated),
            (Some(SkillTrigger::Model), Some(40))
        );
    }

    #[test]
    fn a_long_session_is_thinned_and_keeps_agents_and_compactions() {
        let mut ev = vec![(None, run("a", None, Some(1), "2026-10-01T12:00:00Z", None))];
        for i in 0..MAX_NODES {
            ev.push((
                None,
                call(if i % 2 == 0 { "Read" } else { "Bash" }, true, None),
            ));
            ev.push((
                Some("a"),
                call(if i % 2 == 0 { "Read" } else { "Bash" }, true, None),
            ));
        }
        ev.insert(5, (None, EventKind::Compaction));
        let t = tree_in(
            ev.into_iter()
                .map(|(a, k)| (a.map(|_: &str| "a"), k))
                .collect(),
        );
        let total = 1 + 1 + 1 + 2 * MAX_NODES;
        assert_eq!(t.thinned_from, Some(total as u64));
        assert!(count_nodes(&t.root) <= MAX_NODES);
        let kinds: Vec<_> = t.root.children.iter().map(|c| c.kind).collect();
        assert!(kinds.contains(&NodeKind::Compaction));
        assert!(kinds.contains(&NodeKind::Agent));
        let calls: u64 = t
            .root
            .children
            .iter()
            .chain(t.root.children.iter().flat_map(|c| &c.children))
            .filter(|c| c.kind == NodeKind::ToolCalls)
            .filter_map(|c| c.count)
            .sum();
        assert_eq!(calls, 2 * MAX_NODES as u64);
    }

    #[test]
    fn the_graph_sums_the_runs_on_edges() {
        let mut se = SessionEvents::new(Session::new("s", Source::ClaudeCode));
        for k in [
            run("a", None, Some(1), "2026-10-01T12:00:00Z", None),
            run(
                "b",
                Some("a"),
                Some(2),
                "2026-10-01T12:01:00Z",
                Some("review"),
            ),
            run("c", None, None, "2026-10-01T12:02:00Z", None),
            request(Some("a"), 4, true, Some(1.0)),
            request(Some("b"), 6, true, Some(0.5)),
            request(Some("c"), 2, true, Some(0.1)),
        ] {
            se.push(None, k);
        }
        let g = call_graph(&[se.clone(), se], &PriceTable::bundled());
        assert_eq!(g.edges.len(), 3);
        let first = &g.edges[0];
        assert_eq!(
            (first.from.as_str(), first.to.as_str(), first.linked),
            ("main", "general-purpose", true)
        );
        assert_eq!(
            (first.runs, first.sessions, first.requests, first.input),
            (2, 2, 2, 8)
        );
        let unlinked = g.edges.iter().find(|e| !e.linked).unwrap();
        assert_eq!(unlinked.from, "main");
        let skill = g.edges.iter().find(|e| e.to == "review").unwrap();
        assert_eq!(skill.from, "general-purpose");
        assert!(call_graph(&[], &PriceTable::bundled()).edges.is_empty());
    }

    #[test]
    fn the_graph_ignores_detail_nodes() {
        let mut se = SessionEvents::new(Session::new("s", Source::ClaudeCode));
        se.push(None, call("Read", true, None));
        se.push(None, EventKind::Compaction);
        let g = call_graph(&[se], &PriceTable::bundled());
        assert!(g.edges.is_empty() && g.nodes.is_empty());
    }
}
