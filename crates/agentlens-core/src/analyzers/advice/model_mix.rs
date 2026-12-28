//! Model mix.

use crate::adapter::Period;
use crate::analyzers::advice::Inputs;
use crate::analyzers::advice::common::{TOP, finding, n, share};
use crate::analyzers::advice::types::{
    CACHE_READ_WEIGHT, CACHE_WRITE_WEIGHT, Confidence, Finding, FindingKind, INPUT_WEIGHT, Impact,
    Item,
};
use crate::model::{EventKind, SessionEvents, Source, Usage};
use crate::prices::PriceTable;
use crate::tokens::Tokens;
use std::collections::BTreeMap;

/// A request is small for the ModelMix finding when it wrote fewer output tokens than this ...
pub const SMALL_OUTPUT_TOKENS: u64 = 500;

/// ... and sent fewer input tokens (input, cache read and cache write) than this. Together they keep it
/// below the requests of the Context size finding.
pub const SMALL_CONTEXT_TOKENS: u64 = 50_000;

/// The ModelMix finding needs at least this many small requests on the costliest model of a client.
pub const MIN_MODEL_MIX_REQUESTS: u64 = 20;

/// The ModelMix finding needs a saving of at least this share of the period's cost (0.05 is 5 %).
pub const MIN_MODEL_MIX_SHARE: f64 = 0.05;

/// What a [`ModelMixRow`] ranks its models by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MixBasis {
    /// The list input price of the price table; the row has a saving in USD.
    #[default]
    ListPrice,
    /// The measured AI credits per weighted input token; the row has no saving in USD.
    Credits,
}

/// The small requests of the costliest model of one client, and what the next cheaper model would have cost.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelMixRow {
    pub source: Option<Source>,
    pub basis: MixBasis,
    /// The model with the highest list input price (or, for [`MixBasis::Credits`], the highest rate of
    /// measured AI credits per token) that ran at this client.
    pub model: String,
    /// The next lower list price (or credit rate) among the models that ran at this client.
    pub cheaper: String,
    /// For [`MixBasis::Credits`]: the rate of `model` divided by the rate of `cheaper`.
    pub ratio: f64,
    /// For [`MixBasis::Credits`]: the AI credits of the small requests, and of all requests of the client.
    pub credits: f64,
    pub client_credits: f64,
    /// All requests of `model`, main agent and subagents.
    pub requests: u64,
    /// Those with `output < SMALL_OUTPUT_TOKENS` and `total_input() < SMALL_CONTEXT_TOKENS`.
    pub small_requests: u64,
    /// Of the small requests, those a subagent made.
    pub subagent_requests: u64,
    /// The input of the small requests split by token class.
    pub input_tokens: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// `false` if one of the small requests was estimated, not reported.
    pub measured: bool,
    /// The saving in USD: the cost on `model` minus the cost on `cheaper`, summed over the small requests.
    pub usd: f64,
}

impl ModelMixRow {
    pub fn tokens(&self) -> u64 {
        self.input_tokens + self.cache_read + self.cache_write
    }
}

/// The input of the ModelMix finding: one row per client with a pair of models.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelMixUse {
    pub rows: Vec<ModelMixRow>,
    /// What all requests of the period cost, for the share of the saving: the reported cost, else the
    /// computed one; requests without a price are not in it.
    pub period_usd: f64,
    /// Small requests of models without a price (or without any model): they are on no pair, so they
    /// are left out of the saving; counted here so that a note can say so.
    pub unpriced_requests: u64,
}

/// The costliest entry (ties: the first by name) of `models`, optionally only below a price.
fn priciest(models: &BTreeMap<String, f64>, below: Option<f64>) -> Option<(&String, f64)> {
    let mut best: Option<(&String, f64)> = None;
    for (m, &p) in models {
        if below.is_some_and(|b| p >= b) {
            continue;
        }
        if best.is_none_or(|(_, bp)| p > bp) {
            best = Some((m, p));
        }
    }
    best
}

/// The input of the ModelMix finding.
///
/// Per client, the costliest model is the priced model with the highest list input price among those that
/// ran in the period, the cheaper one the next lower list price among the priced models that ran there; a
/// client with one priced model has no pair. A request's model is `Usage.model`, else the session's. The
/// saving of a small request is `PriceTable::compute(costliest) - PriceTable::compute(cheaper)` on its own
/// tokens. A client without such a pair is ranked by measured AI credits per weighted input token
/// instead (no USD saving); the two bases are never mixed.
pub fn model_mix_saving(
    sessions: &[SessionEvents],
    period: &Period,
    prices: &PriceTable,
) -> ModelMixUse {
    let model_of =
        |se: &SessionEvents, u: &Usage| u.model.clone().or_else(|| se.session.model.clone());
    let list_price = |m: &str| prices.rates(m, 0).map(|r| r.input);
    let mut out = ModelMixUse::default();
    // Per client: the priced models that ran, with their list input price.
    let mut ran: BTreeMap<Source, BTreeMap<String, f64>> = BTreeMap::new();
    for se in sessions {
        for e in se.events.iter().filter(|e| period.counts(&se.session, e)) {
            let EventKind::Usage(u) = &e.kind else {
                continue;
            };
            let mut usage = u.clone();
            usage.model = model_of(se, u);
            if let Some(m) = &usage.model
                && let Some(p) = list_price(m)
            {
                ran.entry(se.session.source)
                    .or_default()
                    .insert(m.clone(), p);
            }
            if let Some(c) = prices.cost(&usage) {
                out.period_usd += c.usd;
            }
        }
    }
    let mut pairs: BTreeMap<Source, (String, String)> = BTreeMap::new();
    for (source, models) in &ran {
        if let Some((top, price)) = priciest(models, None)
            && let Some((cheaper, _)) = priciest(models, Some(price))
        {
            pairs.insert(*source, (top.clone(), cheaper.clone()));
        }
    }
    // A client without a pair of list-priced models: rank its models by measured credits per weighted
    // input token. The two bases are never mixed within a client.
    let weighted = |u: &Usage| {
        u.input as f64 * INPUT_WEIGHT
            + u.cache_write as f64 * CACHE_WRITE_WEIGHT
            + u.cache_read as f64 * CACHE_READ_WEIGHT
    };
    // Per client and model: (credits, weighted input) of the requests that carry credits.
    let mut spent: BTreeMap<Source, BTreeMap<String, (f64, f64)>> = BTreeMap::new();
    let mut client_credits: BTreeMap<Source, f64> = BTreeMap::new();
    for se in sessions {
        let source = se.session.source;
        if pairs.contains_key(&source) {
            continue;
        }
        for e in se.events.iter().filter(|e| period.counts(&se.session, e)) {
            let EventKind::Usage(u) = &e.kind else {
                continue;
            };
            let (Some(credits), Some(model)) = (u.ai_credits, model_of(se, u)) else {
                continue;
            };
            let entry = spent
                .entry(source)
                .or_default()
                .entry(model)
                .or_insert((0.0, 0.0));
            entry.0 += credits;
            entry.1 += weighted(u);
            *client_credits.entry(source).or_insert(0.0) += credits;
        }
    }
    // Per client: (costliest, cheaper, rate of the costliest / rate of the cheaper).
    let mut credit_pairs: BTreeMap<Source, (String, String, f64)> = BTreeMap::new();
    for (source, models) in &spent {
        let rates: BTreeMap<String, f64> = models
            .iter()
            .filter(|(_, (c, w))| *c > 0.0 && *w > 0.0)
            .map(|(m, (c, w))| (m.clone(), c / w))
            .collect();
        if let Some((top, rate)) = priciest(&rates, None)
            && let Some((cheaper, lower)) = priciest(&rates, Some(rate))
        {
            credit_pairs.insert(*source, (top.clone(), cheaper.clone(), rate / lower));
        }
    }
    let mut rows: BTreeMap<Source, ModelMixRow> = BTreeMap::new();
    for se in sessions {
        let source = se.session.source;
        for e in se.events.iter().filter(|e| period.counts(&se.session, e)) {
            let EventKind::Usage(u) = &e.kind else {
                continue;
            };
            let small = u.output < SMALL_OUTPUT_TOKENS && u.total_input() < SMALL_CONTEXT_TOKENS;
            let model = model_of(se, u);
            if let Some((top, cheaper, ratio)) = credit_pairs.get(&source) {
                if model.as_deref() != Some(top.as_str()) {
                    continue;
                }
                let row = rows.entry(source).or_insert_with(|| ModelMixRow {
                    source: Some(source),
                    basis: MixBasis::Credits,
                    model: top.clone(),
                    cheaper: cheaper.clone(),
                    ratio: *ratio,
                    client_credits: client_credits.get(&source).copied().unwrap_or(0.0),
                    measured: true,
                    ..ModelMixRow::default()
                });
                row.requests += 1;
                if small {
                    row.small_requests += 1;
                    row.subagent_requests += u64::from(u.subagent);
                    row.measured &= u.measured;
                    row.input_tokens += u.input;
                    row.cache_read += u.cache_read;
                    row.cache_write += u.cache_write;
                    row.credits += u.ai_credits.unwrap_or(0.0);
                }
                continue;
            }
            if model.as_deref().and_then(list_price).is_none() {
                out.unpriced_requests += u64::from(small);
                continue;
            }
            let Some((top, cheaper)) = pairs.get(&source) else {
                continue;
            };
            if model.as_deref() != Some(top.as_str()) {
                continue;
            }
            let row = rows.entry(source).or_insert_with(|| ModelMixRow {
                source: Some(source),
                model: top.clone(),
                cheaper: cheaper.clone(),
                measured: true,
                ..ModelMixRow::default()
            });
            row.requests += 1;
            if !small {
                continue;
            }
            row.small_requests += 1;
            row.subagent_requests += u64::from(u.subagent);
            row.measured &= u.measured;
            row.input_tokens += u.input;
            row.cache_read += u.cache_read;
            row.cache_write += u.cache_write;
            if let (Some(now), Some(then)) = (prices.compute(top, u), prices.compute(cheaper, u)) {
                row.usd += now - then;
            }
        }
    }
    out.rows = rows.into_values().collect();
    out
}

/// Small requests on the costliest model of a client, next to the cheaper model it also ran. A client
/// whose models have a list price is ranked by USD; one without, by measured AI credits per token.
pub(super) fn add(input: &Inputs, findings: &mut Vec<(Finding, f64)>, model_mix: &ModelMixUse) {
    let total_tokens = input.total_tokens;
    let small_rows = |basis: MixBasis| -> Vec<&ModelMixRow> {
        model_mix
            .rows
            .iter()
            .filter(|r| r.basis == basis && r.small_requests >= MIN_MODEL_MIX_REQUESTS)
            .collect()
    };
    let mut list_rows = small_rows(MixBasis::ListPrice);
    let list_usd: f64 = list_rows.iter().map(|r| r.usd).sum();
    if !(list_usd > 0.0 && list_usd >= MIN_MODEL_MIX_SHARE * model_mix.period_usd) {
        list_rows.clear();
    }
    let mix_usd = if list_rows.is_empty() { 0.0 } else { list_usd };
    let mut credit_rows = small_rows(MixBasis::Credits);
    credit_rows.retain(|r| r.credits > 0.0 && r.credits >= MIN_MODEL_MIX_SHARE * r.client_credits);
    if !list_rows.is_empty() || !credit_rows.is_empty() {
        list_rows.sort_by(|a, b| b.usd.total_cmp(&a.usd).then_with(|| a.model.cmp(&b.model)));
        credit_rows.sort_by(|a, b| {
            b.ratio
                .total_cmp(&a.ratio)
                .then_with(|| a.model.cmp(&b.model))
        });
        let mix: Vec<&ModelMixRow> = list_rows.iter().chain(&credit_rows).copied().collect();
        let pct = |part: u64, whole: u64| share(part, whole).unwrap_or(0.0) * 100.0;
        let items: Vec<Item> = mix
            .iter()
            .take(TOP)
            .map(|r| {
                let basis = match r.basis {
                    MixBasis::ListPrice => format!("~${:.2} saved on {}", r.usd, r.cheaper),
                    MixBasis::Credits => format!(
                        "costliest by measured AI credits per token, {:.1} times {}",
                        r.ratio, r.cheaper
                    ),
                };
                Item {
                    name: r.model.clone(),
                    tokens: Tokens {
                        count: r.tokens(),
                        measured: r.measured,
                    },
                    requests: r.small_requests,
                    detail: format!(
                        "{} of {} requests small ({:.1}%), {:.1}% of them by subagents; {}",
                        n(r.small_requests),
                        n(r.requests),
                        pct(r.small_requests, r.requests),
                        pct(r.subagent_requests, r.small_requests),
                        basis
                    ),
                    referenced_by: Vec::new(),
                    session_id: None,
                }
            })
            .collect();
        let tokens: u64 = mix.iter().map(|r| r.tokens()).sum();
        let measured = mix.iter().all(|r| r.measured);
        let mut f = finding(
            FindingKind::ModelMix,
            mix.len(),
            items,
            Some(Tokens {
                count: tokens,
                measured,
            }),
        );
        f.share_of_total_tokens = share(tokens, total_tokens.count);
        f.impact = Impact {
            saving: Tokens::estimated(0),
            saving_usd: (!list_rows.is_empty()).then_some(mix_usd),
            confidence: Confidence::Inferred,
        };
        let small_def = format!(
            "A request is small with fewer than {} output tokens and fewer than {} tokens of input.",
            n(SMALL_OUTPUT_TOKENS),
            n(SMALL_CONTEXT_TOKENS)
        );
        if !list_rows.is_empty() {
            f.notes.push(format!(
                "{small_def} The saving is what the same tokens would have cost on the next cheaper model that ran in the same client, {:.1}% of the period's cost (~${:.2}); it assumes that model could have answered them, so it is inferred. A model switch saves cost, not tokens.",
                mix_usd / model_mix.period_usd * 100.0,
                model_mix.period_usd
            ));
        }
        if !credit_rows.is_empty() {
            f.notes.push(format!(
                "{}The ranking of {} rests on the AI credits the client measured per weighted input token, not on a list price. Credits are not USD, so there is no saving in USD for these rows. The same assumption holds: the cheaper model could have answered the small requests, so it is inferred. A model switch saves cost, not tokens.",
                if list_rows.is_empty() {
                    format!("{small_def} ")
                } else {
                    String::new()
                },
                if list_rows.is_empty() { "these rows" } else { "the rows by credits" },
            ));
        }
        if !measured {
            f.notes
                .push("Some requests are estimated, not reported by the client.".to_owned());
        }
        if model_mix.unpriced_requests > 0 && !list_rows.is_empty() {
            f.notes.push(format!(
                "{} small requests had no price for their model; they are not in the saving.",
                n(model_mix.unpriced_requests)
            ));
        }
        findings.push((f, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzers::advice::analyze_with;
    use crate::analyzers::advice::cache_expiry::CacheExpiryUse;
    use crate::analyzers::advice::context_hygiene::ContextHygieneUse;
    use crate::analyzers::advice::context_size::ContextSaving;
    use crate::analyzers::advice::delegation::DelegationUse;
    use crate::analyzers::advice::no_outcome::NoOutcomeUse;
    use crate::analyzers::advice::pricing::Pricing;
    use crate::analyzers::advice::retry_loops::RetryLoopUse;
    use crate::analyzers::advice::stuck_session::StuckUse;
    use crate::analyzers::advice::test_support::Req;
    use crate::analyzers::advice::test_support::{by_the_minute, from_event};
    use crate::analyzers::advice::test_support::{close, find, find_none, report, requests};
    use crate::analyzers::advice::types::AdviceReport;
    use crate::references::References;

    /// $5 input / $0.5 cache read for `big`, $1 / $0.1 for `small`, `mid` in between.
    fn mix_prices() -> PriceTable {
        PriceTable::parse(
            r#"{
                "big": {"input": 5.0, "output": 25.0, "cache_write": 6.0, "cache_read": 0.5},
                "mid": {"input": 3.0, "output": 15.0, "cache_write": 3.5, "cache_read": 0.3},
                "small": {"input": 1.0, "output": 5.0, "cache_write": 1.25, "cache_read": 0.1}
            }"#,
        )
        .unwrap()
    }

    fn mix_advice(sessions: &[SessionEvents]) -> AdviceReport {
        let table = mix_prices();
        analyze_with(
            &report(vec![]),
            &References::new(),
            &[],
            &ContextSaving::default(),
            &RetryLoopUse::default(),
            &model_mix_saving(sessions, &Period::default(), &table),
            &ContextHygieneUse::default(),
            &DelegationUse::default(),
            &NoOutcomeUse::default(),
            &CacheExpiryUse::default(),
            &StuckUse::default(),
            &Pricing::from_sessions(sessions, &Period::default(), &table),
        )
    }

    /// `count` small requests of 1,000 input tokens on `model`, the first `subagents` of them by subagents.
    fn small(model: &'static str, count: usize, subagents: usize) -> Vec<Req<'static>> {
        (0..count)
            .map(|i| (model, 1_000, 0, 0, i < subagents))
            .collect()
    }

    #[test]
    fn small_requests_on_the_costliest_model_are_priced_on_the_next_cheaper_one() {
        let mut reqs = small("big", 20, 5);
        reqs.push(("big", 60_000, 0, 0, false)); // large: not small
        reqs.push(("small", 1_000, 0, 0, false));
        reqs.push(("mid", 1_000, 0, 0, false)); // the next lower price is mid, not small
        let a = mix_advice(&[requests("s", &reqs)]);
        let f = find(&a, FindingKind::ModelMix);
        // 20 requests × 1,000 input × ($5 - $3) per million = $0.04.
        assert!(
            close(f.impact.saving_usd, 0.04),
            "{:?}",
            f.impact.saving_usd
        );
        assert_eq!(f.impact.confidence, Confidence::Inferred);
        assert_eq!(f.items[0].name, "big");
        assert_eq!((f.items[0].requests, f.items[0].tokens.count), (20, 20_000));
        let detail = &f.items[0].detail;
        assert!(detail.contains("20 of 21 requests small"), "{detail}");
        assert!(detail.contains("25.0% of them by subagents"), "{detail}");
        assert!(detail.ends_with("saved on mid"), "{detail}");
        assert_eq!(f.total, Some(Tokens::measured(20_000)));
        assert!(f.notes.iter().any(|n| n.contains("inferred")));
    }

    #[test]
    fn a_single_model_is_no_finding() {
        let a = mix_advice(&[requests("s", &small("big", 40, 0))]);
        assert!(find_none(&a, FindingKind::ModelMix));
    }

    #[test]
    fn fewer_than_the_minimum_of_small_requests_is_no_finding() {
        let mut reqs = small("big", 19, 0);
        reqs.push(("mid", 1_000, 0, 0, false));
        assert!(find_none(
            &mix_advice(&[requests("s", &reqs)]),
            FindingKind::ModelMix
        ));
        reqs.push(("big", 1_000, 0, 0, false));
        assert!(!find_none(
            &mix_advice(&[requests("s", &reqs)]),
            FindingKind::ModelMix
        ));
    }

    #[test]
    fn a_saving_below_five_percent_of_the_cost_is_no_finding() {
        // The saving is $0.04; one large request of 10M tokens costs $50.
        let mut reqs = small("big", 20, 0);
        reqs.push(("mid", 1_000, 0, 0, false));
        reqs.push(("big", 10_000_000, 0, 0, false));
        assert!(find_none(
            &mix_advice(&[requests("s", &reqs)]),
            FindingKind::ModelMix
        ));
    }

    #[test]
    fn requests_without_a_price_are_left_out_and_noted() {
        let mut reqs = small("big", 20, 0);
        reqs.push(("mid", 1_000, 0, 0, false));
        reqs.extend(small("mystery", 3, 0));
        let sessions = [requests("s", &reqs)];
        let m = model_mix_saving(&sessions, &Period::default(), &mix_prices());
        assert_eq!((m.unpriced_requests, m.rows[0].small_requests), (3, 20));
        let a = mix_advice(&sessions);
        let f = find(&a, FindingKind::ModelMix);
        assert!(close(f.impact.saving_usd, 0.04));
        assert!(
            f.notes
                .iter()
                .any(|n| n.contains("3 small requests had no price"))
        );
    }

    #[test]
    fn the_pair_is_chosen_per_client() {
        use crate::model::Session;
        let mut other = requests("o", &small("small", 30, 0));
        other.session = Session::new("o", Source::CopilotCli);
        // Claude Code has big and mid, Copilot CLI only small: one finding row, for Claude Code.
        let mut reqs = small("big", 20, 0);
        reqs.push(("mid", 1_000, 0, 0, false));
        let m = model_mix_saving(
            &[requests("s", &reqs), other],
            &Period::default(),
            &mix_prices(),
        );
        assert_eq!(m.rows.len(), 1);
        assert_eq!(m.rows[0].source, Some(Source::ClaudeCode));
    }

    /// A Copilot CLI session of requests of `input` tokens with these credits: (model, input, credits).
    fn credited(id: &str, source: Source, reqs: &[(&str, u64, Option<f64>)]) -> SessionEvents {
        let mut s = requests(
            id,
            &reqs
                .iter()
                .map(|&(m, i, _)| (m, i, 0, 0, false))
                .collect::<Vec<_>>(),
        );
        s.session.source = source;
        for (e, &(_, _, c)) in s.events.iter_mut().zip(reqs) {
            if let EventKind::Usage(u) = &mut e.kind {
                u.ai_credits = c;
            }
        }
        s
    }

    /// 25 small requests on `gpt-6-luna` (0.003 credits per 1,000 tokens) and 5 on `mai-code-1.1-flash`
    /// (0.001 per 1,000).
    fn copilot_pair() -> Vec<(&'static str, u64, Option<f64>)> {
        let mut reqs = vec![("gpt-6-luna", 1_000, Some(0.003)); 25];
        reqs.extend(vec![("mai-code-1.1-flash", 1_000, Some(0.001)); 5]);
        reqs
    }

    #[test]
    fn models_without_a_list_price_are_ranked_by_measured_credits_per_token() {
        let s = credited("c", Source::CopilotCli, &copilot_pair());
        let a = mix_advice(&[s]);
        let f = find(&a, FindingKind::ModelMix);
        assert_eq!(f.impact.saving_usd, None);
        assert_eq!(f.items[0].name, "gpt-6-luna");
        let d = &f.items[0].detail;
        assert!(d.contains("25 of 25 requests small"), "{d}");
        assert!(
            d.ends_with("costliest by measured AI credits per token, 3.0 times mai-code-1.1-flash"),
            "{d}"
        );
        assert!(f.notes.iter().any(|n| n.contains("AI credits")
            && n.contains("not USD")
            && n.contains("could have answered")));
        // No saving: it ranks after a finding with one.
        assert_eq!(f.rank as usize, a.findings.len());
    }

    #[test]
    fn the_credit_ranked_small_requests_are_not_counted_as_unpriced() {
        let sessions = [credited("c", Source::CopilotCli, &copilot_pair())];
        let m = model_mix_saving(&sessions, &Period::default(), &mix_prices());
        assert_eq!(m.unpriced_requests, 0);
        assert_eq!(m.rows.len(), 1);
        assert_eq!(m.rows[0].basis, MixBasis::Credits);
    }

    #[test]
    fn a_list_priced_pair_and_a_credit_ranked_pair_show_both_rows() {
        let mut reqs = small("big", 20, 0);
        reqs.push(("mid", 1_000, 0, 0, false));
        let a = mix_advice(&[
            requests("s", &reqs),
            credited("c", Source::CopilotCli, &copilot_pair()),
        ]);
        let f = find(&a, FindingKind::ModelMix);
        assert_eq!(f.count, 2);
        assert!(close(f.impact.saving_usd, 0.04), "{:?}", f.impact);
        let names: Vec<&str> = f.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["big", "gpt-6-luna"]);
    }

    #[test]
    fn credits_on_one_model_one_model_or_below_a_gate_are_no_credit_row() {
        let none = |reqs: Vec<(&str, u64, Option<f64>)>| {
            find_none(
                &mix_advice(&[credited("c", Source::CopilotCli, &reqs)]),
                FindingKind::ModelMix,
            )
        };
        // One model.
        assert!(none(vec![("gpt-6-luna", 1_000, Some(0.003)); 30]));
        // Credits on one model only: the other has no rate.
        let mut one = vec![("gpt-6-luna", 1_000, Some(0.003)); 25];
        one.extend(vec![("mai-code-1.1-flash", 1_000, None); 5]);
        assert!(none(one));
        // Below 20 small requests on the costlier model.
        let mut few = vec![("gpt-6-luna", 1_000, Some(0.003)); 19];
        few.extend(vec![("mai-code-1.1-flash", 1_000, Some(0.001)); 5]);
        assert!(none(few));
        // The small requests are under 5% of the client's credits.
        let mut share = vec![("gpt-6-luna", 1_000, Some(0.003)); 20];
        share.push(("gpt-6-luna", 60_000, Some(180.0)));
        share.push(("mai-code-1.1-flash", 1_000, Some(0.001)));
        assert!(none(share));
    }

    #[test]
    fn only_the_requests_and_models_of_the_period_are_compared() {
        let mut reqs = small("small", 1, 0);
        reqs.extend(small("big", 3, 0));
        reqs.extend(small("mid", 1, 0));
        let se = [by_the_minute(requests("s", &reqs))];
        let whole = model_mix_saving(&se, &from_event(2), &mix_prices());
        assert_eq!(whole.rows[0].small_requests, 2);
        // 2 × 1,000 × $5 and 1,000 × $3 per million.
        assert!((whole.period_usd - 0.013).abs() < 1e-12);
        let before = from_event(4);
        assert_eq!(
            model_mix_saving(&se, &before, &mix_prices()).rows,
            [],
            "one model ran"
        );
    }
}
