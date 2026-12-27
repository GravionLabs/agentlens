//! What the findings share: number formats and the empty finding.

use crate::analyzers::advice::types::{Finding, FindingKind, Impact, Item};
use crate::tokens::Tokens;

/// Ranked findings list this many items; `count` says how many there were.
pub const TOP: usize = 10;

/// A recognizable name for a session: the project folder and the start of the id.
pub(super) fn session_label(project: Option<&std::path::Path>, id: &str) -> String {
    let short: String = id.chars().take(8).collect();
    let folder = project
        .map(|p| p.to_string_lossy().into_owned())
        .and_then(|p| {
            p.trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .filter(|f| !f.is_empty())
                .map(str::to_owned)
        });
    match folder {
        Some(f) => format!("{f} · {short}"),
        None => format!("(no project) · {short}"),
    }
}

/// `1234567` -> `1,234,567`.
pub(crate) fn n(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `1234567` -> `1.2M`, `12345` -> `12.3k`, small numbers as they are.
pub(super) fn short_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}k", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

pub(super) fn times(count: u32) -> String {
    if count == 1 {
        "once".into()
    } else {
        format!("{count} times")
    }
}

pub(super) fn sum(items: &[Item]) -> Tokens {
    Tokens {
        count: items.iter().map(|i| i.tokens.count).sum(),
        measured: !items.is_empty() && items.iter().all(|i| i.tokens.measured),
    }
}

pub(super) fn share(part: u64, whole: u64) -> Option<f64> {
    (whole > 0).then(|| part as f64 / whole as f64)
}

pub(super) fn finding(
    kind: FindingKind,
    count: usize,
    items: Vec<Item>,
    total: Option<Tokens>,
) -> Finding {
    Finding {
        rank: 0,
        kind,
        explanation: kind.explanation().to_owned(),
        action: kind.action().to_owned(),
        count: count as u32,
        total,
        share_of_baseline: None,
        share_of_total_tokens: None,
        items,
        notes: Vec::new(),
        impact: Impact::none(),
    }
}
