//! Context hygiene.

use crate::adapter::Period;
use crate::analyzers::advice::Inputs;
use crate::analyzers::advice::common::{TOP, finding, n, session_label, share};
use crate::analyzers::advice::context_size::{ContextSaving, add_growth_saving};
use crate::analyzers::advice::model_mix::SMALL_CONTEXT_TOKENS;
use crate::analyzers::advice::types::{Confidence, Finding, FindingKind, Impact, Item, Split};
use crate::analyzers::flow;
use crate::analyzers::skills::LARGE_CONTEXT_TOKENS;
use crate::model::{EventKind, SessionEvents, Source};
use crate::prices::PriceTable;
use crate::tokens::Tokens;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A session compacted at least this many times carried its context on through several tasks
/// (ContextHygiene).
pub const MANY_COMPACTIONS: usize = 2;

/// A session that never compacted is listed by ContextHygiene when the average context of its last
/// quarter of main-agent requests is at least this many times that of its first quarter ...
pub const CONTEXT_GROWTH_FACTOR: f64 = 3.0;

/// ... and it has at least this many main-agent requests ...
pub const MIN_GROWTH_REQUESTS: usize = 20;

/// ... and the late average is at least this many tokens (the value of [`SMALL_CONTEXT_TOKENS`]).
pub const MIN_GROWTH_LATE_TOKENS: u64 = SMALL_CONTEXT_TOKENS;

/// The ContextHygiene finding needs at least this many flagged sessions ...
pub const MIN_HYGIENE_SESSIONS: usize = 3;

/// ... and a saving of at least this share of the period's cost (0.05 is 5 %); of the period's tokens
/// when the period has no price at all.
pub const MIN_HYGIENE_SHARE: f64 = 0.05;

/// A session of a client that records no `/clear` counts as a fresh start (an estimate) when it began at
/// most this many seconds after another session of the same client, project and branch ended.
pub const CLEAR_PROXY_SECONDS: i64 = 60;

/// One session the ContextHygiene finding flags, with its evidence.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HygieneSession {
    pub source: Option<Source>,
    pub session: String,
    pub project: Option<PathBuf>,
    /// Main-agent requests of the whole session, like all its evidence below.
    pub requests: u64,
    /// The context of the first and of the largest main-agent request.
    pub first_tokens: u64,
    pub peak_tokens: u64,
    pub compactions: u64,
    /// The average context right before a compaction; `None` without one.
    pub before_compaction: Option<u64>,
    /// The limit the session was compared with (see [`flow::SessionGrowth`]), if one is known.
    pub window: Option<u64>,
    pub near_limit: bool,
    /// The average context of the first and of the last quarter of the main-agent requests, set when the
    /// session was listed for strong growth ([`CONTEXT_GROWTH_FACTOR`]); `None` otherwise.
    pub growth: Option<(u64, u64)>,
    /// Fresh starts: recorded `/clear` events (measured), or 1 if the proxy saw one (estimated).
    pub clears: u64,
    pub clears_measured: bool,
    /// The saving on its requests of the period (see [`hygiene_saving`]) and whether its requests were measured.
    pub saved: u64,
    pub measured: bool,
}

/// The input of the ContextHygiene finding.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContextHygieneUse {
    /// The flagged sessions, largest peak first.
    pub sessions: Vec<HygieneSession>,
    /// The saving over the main-agent requests of the period in the flagged sessions (`requests` counts
    /// them all).
    pub saving: ContextSaving,
    /// The part of [`context_saving`](crate::analyzers::advice::context_saving) that lies in the flagged sessions: what the Context size finding
    /// leaves out when this finding is shown.
    pub overlap: ContextSaving,
    /// What all requests of the period cost, for the share of the saving: the reported cost, else the
    /// computed one; requests without a price are not in it.
    pub period_usd: f64,
    /// Sessions of the period that started fresh: after a recorded `/clear`, and by the proxy.
    pub fresh_measured: u64,
    pub fresh_estimated: u64,
}

/// Clients that record a `/clear` as [`EventKind::Clear`]; the others count with the proxy.
fn records_clear(source: Source) -> bool {
    source == Source::ClaudeCode
}

/// The fresh starts of every session, `(count, measured)`: the recorded [`EventKind::Clear`] events of a
/// client that records them, else 1 when the session began at most [`CLEAR_PROXY_SECONDS`] after another
/// session of the same client, project and branch ended (an estimate). The same branch on purpose: an
/// unattended queue starts a fresh session per task on another branch, and that is no `/clear`.
fn fresh_starts(sessions: &[SessionEvents]) -> Vec<(u64, bool)> {
    type Key<'a> = (Source, Option<&'a std::path::Path>, Option<&'a str>);
    fn key(se: &SessionEvents) -> Key<'_> {
        (
            se.session.source,
            se.session.project_dir.as_deref(),
            se.session.branch.as_deref(),
        )
    }
    // Per key of the proxy: the end of each session (in milliseconds) and its index, sorted.
    let mut ends: BTreeMap<Key, Vec<(i64, usize)>> = BTreeMap::new();
    for (i, se) in sessions.iter().enumerate() {
        if records_clear(se.session.source) {
            continue;
        }
        if let Some(end) = se.session.ended_at {
            ends.entry(key(se))
                .or_default()
                .push((end.as_millisecond(), i));
        }
    }
    for v in ends.values_mut() {
        v.sort_unstable();
    }
    sessions
        .iter()
        .enumerate()
        .map(|(i, se)| {
            if records_clear(se.session.source) {
                let clears = se
                    .events
                    .iter()
                    .filter(|e| matches!(e.kind, EventKind::Clear))
                    .count() as u64;
                return (clears, true);
            }
            let Some(start) = se.session.started_at.map(|t| t.as_millisecond()) else {
                return (0, false);
            };
            let window = CLEAR_PROXY_SECONDS * 1_000;
            let after = ends.get(&key(se)).is_some_and(|v| {
                let from = v.partition_point(|&(end, _)| end < start - window);
                v[from..]
                    .iter()
                    .take_while(|&&(end, _)| end <= start)
                    .any(|&(_, j)| j != i)
            });
            (u64::from(after), false)
        })
        .collect()
}

/// The average context of the first and of the last quarter of the main-agent requests of a session that
/// grew strongly: at least [`MIN_GROWTH_REQUESTS`] requests, a late average of at least
/// [`MIN_GROWTH_LATE_TOKENS`] and [`CONTEXT_GROWTH_FACTOR`] times the early one. `None` otherwise.
fn strong_growth(se: &SessionEvents) -> Option<(u64, u64)> {
    let sizes: Vec<u64> = se
        .events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::Usage(u) if !u.subagent => Some(u.total_input()),
            _ => None,
        })
        .collect();
    if sizes.len() < MIN_GROWTH_REQUESTS {
        return None;
    }
    let quarter = sizes.len() / 4;
    let average = |part: &[u64]| part.iter().sum::<u64>() / part.len() as u64;
    let early = average(&sizes[..quarter]);
    let late = average(&sizes[sizes.len() - quarter..]);
    (late >= MIN_GROWTH_LATE_TOKENS && late as f64 >= CONTEXT_GROWTH_FACTOR * early as f64)
        .then_some((early, late))
}

/// The input of the ContextHygiene finding.
///
/// The sessions that end in the period are judged, each by all its events. A session is flagged when it reached the near-limit flag of [`flow::SessionGrowth`] without a
/// compaction, has at least [`MANY_COMPACTIONS`] compactions, or never compacted and its context grew
/// strongly (see [`strong_growth`]). The saving is, on every main-agent
/// request of the period in a flagged session, the input above the size of the session's first main-agent request (the
/// quantity of [`context_saving`](crate::analyzers::advice::context_saving) without its threshold), priced per request with its own model.
pub fn hygiene_saving(
    sessions: &[SessionEvents],
    period: &Period,
    prices: &PriceTable,
) -> ContextHygieneUse {
    let mut out = ContextHygieneUse::default();
    let fresh = fresh_starts(sessions);
    for (se, &(count, measured)) in sessions.iter().zip(&fresh) {
        if count > 0 && period.ends_in(&se.session) {
            if measured {
                out.fresh_measured += 1;
            } else {
                out.fresh_estimated += 1;
            }
        }
    }
    for se in sessions {
        for e in se.events.iter().filter(|e| period.counts(&se.session, e)) {
            let EventKind::Usage(u) = &e.kind else {
                continue;
            };
            let mut usage = u.clone();
            if usage.model.is_none() {
                usage.model = se.session.model.clone();
            }
            if let Some(c) = prices.cost(&usage) {
                out.period_usd += c.usd;
            }
        }
    }
    let index: std::collections::HashMap<(Source, &str), usize> = sessions
        .iter()
        .enumerate()
        .map(|(i, se)| ((se.session.source, se.session.id.as_str()), i))
        .collect();
    for g in flow::growth(sessions, prices).sessions {
        let compactions = g.compactions.len();
        let Some(&i) = index.get(&(g.source, g.session.as_str())) else {
            continue;
        };
        let se = &sessions[i];
        if !period.ends_in(&se.session) {
            continue;
        }
        let growth = if compactions == 0 {
            strong_growth(se)
        } else {
            None
        };
        let flagged = (g.near_limit && compactions == 0)
            || compactions >= MANY_COMPACTIONS
            || growth.is_some();
        if !flagged {
            continue;
        }
        let (saved, measured) = add_growth_saving(&mut out.saving, se, period, prices, 0);
        add_growth_saving(&mut out.overlap, se, period, prices, LARGE_CONTEXT_TOKENS);
        let (clears, clears_measured) = fresh[i];
        out.sessions.push(HygieneSession {
            source: Some(g.source),
            session: g.session,
            project: g.project,
            requests: g.requests,
            first_tokens: g.first_tokens,
            peak_tokens: g.peak_tokens,
            compactions: compactions as u64,
            before_compaction: g
                .compactions
                .iter()
                .sum::<u64>()
                .checked_div(compactions as u64),
            window: g.window,
            near_limit: g.near_limit,
            growth,
            clears,
            clears_measured,
            saved,
            measured,
        });
    }
    out
}

/// What the ContextHygiene finding would save, and whether it is shown.
pub(super) struct Assessment {
    saved: u64,
    usd: Option<f64>,
    share: f64,
    pub(super) show: bool,
}

/// Weighs the finding before Context size, which leaves out the requests of its sessions.
pub(super) fn assess(input: &Inputs, hygiene: &ContextHygieneUse) -> Assessment {
    let total_tokens = input.total_tokens;
    let pricing = input.pricing;
    let hygiene_saved = hygiene.saving.tokens();
    let hygiene_unpriced = Split {
        input: hygiene.saving.unpriced_input as f64,
        cache_read: hygiene.saving.unpriced_cache_read as f64,
        cache_write: hygiene.saving.unpriced_cache_write as f64,
    };
    let hygiene_usd = (hygiene.saving.priced_requests > 0 || pricing.is_priced())
        .then(|| hygiene.saving.usd + pricing.usd(&hygiene_unpriced).unwrap_or(0.0));
    let hygiene_share = match hygiene_usd {
        Some(usd) if hygiene.period_usd > 0.0 => usd / hygiene.period_usd,
        _ => share(hygiene_saved, total_tokens.count).unwrap_or(0.0),
    };
    let show_hygiene = hygiene.sessions.len() >= MIN_HYGIENE_SESSIONS
        && hygiene_saved > 0
        && hygiene_share >= MIN_HYGIENE_SHARE;
    Assessment {
        saved: hygiene_saved,
        usd: hygiene_usd,
        share: hygiene_share,
        show: show_hygiene,
    }
}

/// Sessions that carried their context on: the input above their start on every request.
pub(super) fn add(
    input: &Inputs,
    findings: &mut Vec<(Finding, f64)>,
    hygiene: &ContextHygieneUse,
    assessment: &Assessment,
) {
    let total_tokens = input.total_tokens;
    let pricing = input.pricing;
    let Assessment {
        saved: hygiene_saved,
        usd: hygiene_usd,
        share: hygiene_share,
        show: show_hygiene,
    } = *assessment;
    if show_hygiene {
        let mut rows: Vec<&HygieneSession> = hygiene.sessions.iter().collect();
        rows.sort_by(|a, b| {
            b.saved
                .cmp(&a.saved)
                .then_with(|| a.session.cmp(&b.session))
        });
        let count = |value: u64, one: &str, many: &str| {
            format!("{} {}", n(value), if value == 1 { one } else { many })
        };
        let items: Vec<Item> = rows
            .iter()
            .take(TOP)
            .map(|h| {
                let limit = if h.near_limit {
                    "near the limit"
                } else if h.window.is_some() {
                    "not near the limit"
                } else {
                    "limit unknown"
                };
                let start = match h.before_compaction {
                    Some(before) => format!(
                        "{} tokens before a compaction against {} at the start",
                        n(before),
                        n(h.first_tokens)
                    ),
                    None => format!("{} tokens at the start", n(h.first_tokens)),
                };
                let grew = match h.growth {
                    Some((early, late)) => format!(
                        "; average context grew from {} to {} tokens (first to last quarter)",
                        n(early),
                        n(late)
                    ),
                    None => String::new(),
                };
                Item {
                    name: session_label(h.project.as_deref(), &h.session),
                    tokens: Tokens {
                        count: h.saved,
                        measured: h.measured,
                    },
                    requests: h.requests,
                    detail: format!(
                        "{}, peak {} tokens, {}, {}{}, {limit}; {start}{grew}",
                        count(h.requests, "request", "requests"),
                        n(h.peak_tokens),
                        count(h.compactions, "compaction", "compactions"),
                        if h.clears_measured { "" } else { "~" },
                        count(h.clears, "clear", "clears"),
                    ),
                    referenced_by: Vec::new(),
                    session_id: Some(h.session.clone()),
                }
            })
            .collect();
        let measured = rows.iter().all(|h| h.measured);
        let total = Tokens {
            count: hygiene_saved,
            measured,
        };
        let mut f = finding(FindingKind::ContextHygiene, rows.len(), items, Some(total));
        f.share_of_total_tokens = share(hygiene_saved, total_tokens.count);
        f.impact = Impact {
            saving: Tokens::estimated(hygiene_saved),
            saving_usd: hygiene_usd,
            confidence: Confidence::Inferred,
        };
        f.notes.push(format!(
            "A session is listed when it came near the limit of its context window without a compaction, was compacted at least {MANY_COMPACTIONS} times, or never compacted and its average context grew at least {CONTEXT_GROWTH_FACTOR:.1} times from the first to the last quarter of its main-agent requests (at least {MIN_GROWTH_REQUESTS} requests, a late average of at least {} tokens).",
            n(MIN_GROWTH_LATE_TOKENS)
        ));
        f.notes.push(match hygiene_usd {
            Some(usd) if hygiene.period_usd > 0.0 => format!(
                "The saving is, on every main-agent request of these sessions in the period, the input above the size of the session's first request: {:.1}% of the period's cost (~${:.2} of ~${:.2}). It assumes that the work could have started fresh at that size, so it is inferred.",
                hygiene_share * 100.0,
                usd,
                hygiene.period_usd
            ),
            _ => format!(
                "The saving is, on every main-agent request of these sessions in the period, the input above the size of the session's first request: {:.1}% of the period's tokens (no price known). It assumes that the work could have started fresh at that size, so it is inferred.",
                hygiene_share * 100.0
            ),
        });
        f.notes.push(format!(
            "Fresh starts in the period: {} after a recorded /clear (Claude Code), ~{} by the proxy for the clients that record none (a session that began at most {CLEAR_PROXY_SECONDS} seconds after another of the same client, project and branch ended).",
            n(hygiene.fresh_measured),
            n(hygiene.fresh_estimated)
        ));
        f.notes.push(
            "The requests of these sessions are left out of the Context size saving, so the two savings add up."
                .to_owned(),
        );
        if !measured {
            f.notes
                .push("Some requests are estimated, not reported by the client.".to_owned());
        }
        if hygiene.saving.unpriced_requests > 0 {
            f.notes.push(if pricing.is_priced() {
                format!(
                    "{} of the requests with a saving had no price for their model; they are priced at the period's average price per token class.",
                    n(hygiene.saving.unpriced_requests)
                )
            } else {
                format!(
                    "{} of the requests with a saving had no price for their model; their tokens are in the saving, not in the USD.",
                    n(hygiene.saving.unpriced_requests)
                )
            });
        }
        let weight = Split {
            input: hygiene.saving.input as f64,
            cache_read: hygiene.saving.cache_read as f64,
            cache_write: hygiene.saving.cache_write as f64,
        }
        .weight();
        findings.push((f, weight));
    }
}

#[cfg(test)]
mod tests;
