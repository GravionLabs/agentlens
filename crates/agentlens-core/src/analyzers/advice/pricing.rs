//! The average prices of the period.

use crate::analyzers::advice::types::Split;
use crate::model::{EventKind, SessionEvents};
use crate::prices::PriceTable;

/// The average price per token class over the period, in USD per million tokens: each class weighted
/// with that class's tokens over all priced requests (a class without tokens in the period by the
/// requests). It prices the savings of the findings that do not know their requests (skill listings,
/// bodies, MCP servers).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pricing {
    pub input: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    /// The requests the averages were taken over.
    pub priced_requests: u64,
    /// Requests whose model has no price; they are left out of the averages.
    pub unpriced_requests: u64,
}

impl Pricing {
    /// The averages over all requests of the sessions, main agent and subagents.
    pub fn from_sessions(sessions: &[SessionEvents], prices: &PriceTable) -> Pricing {
        // Per class: price × tokens, tokens and the plain sum of the prices.
        let mut sums = [(0.0f64, 0u64, 0.0f64); 3];
        let mut pricing = Pricing::default();
        for (se, u) in sessions.iter().flat_map(|se| {
            se.events.iter().filter_map(move |e| match &e.kind {
                EventKind::Usage(u) => Some((se, u)),
                _ => None,
            })
        }) {
            // Like `period_totals`: a request without a model takes the session's.
            let Some(r) = u
                .model
                .as_deref()
                .or(se.session.model.as_deref())
                .and_then(|m| prices.rates(m, u.total_input()))
            else {
                pricing.unpriced_requests += 1;
                continue;
            };
            pricing.priced_requests += 1;
            for (sum, (rate, tokens)) in sums.iter_mut().zip([
                (r.input, u.input),
                (r.cache_read, u.cache_read),
                (r.cache_write, u.cache_write),
            ]) {
                sum.0 += rate * tokens as f64;
                sum.1 += tokens;
                sum.2 += rate;
            }
        }
        let average = |(weighted, tokens, plain): (f64, u64, f64)| {
            if tokens > 0 {
                weighted / tokens as f64
            } else if pricing.priced_requests > 0 {
                plain / pricing.priced_requests as f64
            } else {
                0.0
            }
        };
        pricing.input = average(sums[0]);
        pricing.cache_read = average(sums[1]);
        pricing.cache_write = average(sums[2]);
        pricing
    }

    /// `true` if at least one request of the period had a price.
    pub fn is_priced(&self) -> bool {
        self.priced_requests > 0
    }

    pub(super) fn usd(&self, split: &Split) -> Option<f64> {
        self.is_priced().then(|| {
            (split.input * self.input
                + split.cache_read * self.cache_read
                + split.cache_write * self.cache_write)
                / 1_000_000.0
        })
    }
}

/// The cost of all priced requests of the sessions (`None` if no request has a price) and their tokens
/// weighted by class ([`INPUT_WEIGHT`](crate::analyzers::advice::INPUT_WEIGHT) and the others; output is not weighted, no finding saves it).
pub fn period_totals(sessions: &[SessionEvents], prices: &PriceTable) -> (Option<f64>, u64) {
    let mut usd = None;
    let mut weighted = 0.0;
    for se in sessions {
        for e in &se.events {
            let EventKind::Usage(u) = &e.kind else {
                continue;
            };
            let mut usage = u.clone();
            if usage.model.is_none() {
                usage.model = se.session.model.clone();
            }
            if let Some(c) = prices.cost(&usage) {
                *usd.get_or_insert(0.0) += c.usd;
            }
            weighted += Split {
                input: u.input as f64,
                cache_read: u.cache_read as f64,
                cache_write: u.cache_write as f64,
            }
            .weight();
        }
    }
    (usd, weighted.round() as u64)
}
