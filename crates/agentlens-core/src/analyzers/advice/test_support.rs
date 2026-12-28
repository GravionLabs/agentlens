//! Fixtures the tests of more than one finding use.

use crate::adapter::Period;
use crate::analyzers::advice::analyze_with;
use crate::analyzers::advice::cache_expiry::CacheExpiryUse;
use crate::analyzers::advice::context_hygiene::ContextHygieneUse;
use crate::analyzers::advice::context_size::ContextSaving;
use crate::analyzers::advice::delegation::DelegationUse;
use crate::analyzers::advice::mcp_servers::McpServerUse;
use crate::analyzers::advice::model_mix::ModelMixUse;
use crate::analyzers::advice::no_outcome::NoOutcomeUse;
use crate::analyzers::advice::pricing::Pricing;
use crate::analyzers::advice::retry_loops::RetryLoopUse;
use crate::analyzers::advice::stuck_session::StuckUse;
use crate::analyzers::advice::types::{AdviceReport, Finding, FindingKind};
use crate::analyzers::skills::{
    BaselineCost, CarryCost, SkillReport, SkillStats, TriggerCounts, UsageSum,
};
use crate::model::{EventKind, SessionEvents, Source, Usage};
use crate::prices::PriceTable;
use crate::references::References;
use crate::tokens::Tokens;

pub(super) fn skill(
    name: &str,
    installed: bool,
    loads: u32,
    files: u32,
    listed: (u64, u64),
) -> SkillStats {
    SkillStats {
        name: name.into(),
        in_inventory: installed,
        clients: vec![],
        invocations: loads,
        file_uses: files,
        sessions: 0,
        projects: vec![],
        first_used: None,
        last_used: None,
        triggers: TriggerCounts::default(),
        by_source: Default::default(),
        uses_by_day: Default::default(),
        load: Tokens::measured(0),
        unknown_loads: 0,
        carry: CarryCost::default(),
        follow_on: UsageSum::default(),
        attributed: UsageSum::default(),
        quality: Default::default(),
        earlier_loads: Default::default(),
        baseline: BaselineCost {
            requests: listed.0,
            tokens: Tokens::estimated(listed.1),
        },
    }
}

pub(super) fn report(skills: Vec<SkillStats>) -> SkillReport {
    SkillReport {
        sessions: 3,
        skills,
        ..SkillReport::default()
    }
}

/// `analyze_with` without requests and prices.
pub(super) fn with(r: &SkillReport, refs: &References, mcp: &[McpServerUse]) -> AdviceReport {
    analyze_with(
        r,
        refs,
        mcp,
        &ContextSaving::default(),
        &RetryLoopUse::default(),
        &ModelMixUse::default(),
        &ContextHygieneUse::default(),
        &DelegationUse::default(),
        &NoOutcomeUse::default(),
        &CacheExpiryUse::default(),
        &StuckUse::default(),
        &Pricing::default(),
    )
}

pub(super) fn find(r: &AdviceReport, kind: FindingKind) -> &Finding {
    r.findings
        .iter()
        .find(|f| f.kind == kind)
        .unwrap_or_else(|| panic!("{kind:?} missing"))
}

pub(super) fn find_none(r: &AdviceReport, kind: FindingKind) -> bool {
    r.findings.iter().all(|f| f.kind != kind)
}

/// Prices per million tokens: cache read 0.5, input 3, cache write 3.75.
pub(super) fn pricing() -> Pricing {
    Pricing {
        input: 3.0,
        cache_read: 0.5,
        cache_write: 3.75,
        priced_requests: 10,
        unpriced_requests: 0,
    }
}

pub(super) fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-9)
}

/// A price table with one test model: $2 input, $10 output, $2.50 cache write, $0.10 cache read.
pub(super) fn prices() -> PriceTable {
    PriceTable::parse(
        r#"{"test-model": {"input": 2.0, "output": 10.0, "cache_write": 2.5, "cache_read": 0.1}}"#,
    )
    .unwrap()
}

/// One request: (model, input, cache read, cache write, subagent).
pub(super) type Req<'a> = (&'a str, u64, u64, u64, bool);

pub(super) fn requests(id: &str, reqs: &[Req]) -> SessionEvents {
    use crate::model::{Event, Session};
    SessionEvents {
        session: Session::new(id, Source::ClaudeCode),
        events: reqs
            .iter()
            .map(|&(model, input, cache_read, cache_write, subagent)| Event {
                agent_id: None,
                at: None,
                kind: EventKind::Usage(Usage {
                    model: Some(model.into()),
                    input,
                    cache_read,
                    cache_write,
                    subagent,
                    ..Usage::default()
                }),
            })
            .collect(),
        warnings: Vec::new(),
    }
}

pub(super) fn priced(
    r: &SkillReport,
    mcp: &[McpServerUse],
    context: &ContextSaving,
) -> AdviceReport {
    analyze_with(
        r,
        &References::new(),
        mcp,
        context,
        &RetryLoopUse::default(),
        &ModelMixUse::default(),
        &ContextHygieneUse::default(),
        &DelegationUse::default(),
        &NoOutcomeUse::default(),
        &CacheExpiryUse::default(),
        &StuckUse::default(),
        &pricing(),
    )
}

/// The minute `i` of the sessions of [`by_the_minute`].
fn minute(i: usize) -> jiff::Timestamp {
    jiff::Timestamp::from_second(1_790_000_000 + 60 * i as i64).unwrap()
}

/// The session with its event `i` at minute `i`; it starts with the first and ends with the last one.
pub(super) fn by_the_minute(mut se: SessionEvents) -> SessionEvents {
    for (i, e) in se.events.iter_mut().enumerate() {
        e.at = Some(minute(i));
    }
    se.session.started_at = Some(minute(0));
    se.session.ended_at = Some(minute(se.events.len() - 1));
    se
}

/// The period from event `i` of such a session on.
pub(super) fn from_event(i: usize) -> Period {
    Period {
        since: Some(minute(i)),
        until: None,
    }
}

/// The period before event `i` of such a session.
pub(super) fn before_event(i: usize) -> Period {
    Period {
        since: None,
        until: Some(minute(i)),
    }
}
