//! Model prices and the cost of a request (ADR 0002), and the context windows of models.
//!
//! The bundled table only holds prices that were checked against the vendor's
//! price list; a user file can override or extend it. Models without a price
//! stay unpriced, nothing is guessed. The context windows are a second table with the same prefix
//! rule, bundled in `windows.json` and extended by the `context_window` field of the user file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::env::Env;
use crate::inventory::config_home;
use crate::model::Usage;

const BUNDLED: &str = include_str!("../assets/prices.json");
const BUNDLED_WINDOWS: &str = include_str!("../assets/windows.json");

/// The field of an entry that holds the context window of the model, in tokens.
const WINDOW_FIELD: &str = "context_window";

/// The fields that make an entry a price: an entry with none of them only states a window.
const PRICE_FIELDS: &[&str] = &[
    "input",
    "output",
    "cache_write",
    "cache_write_1h",
    "cache_read",
    "above",
];

/// A check date of the bundled table that is more days old than this is too old.
const MAX_CHECK_AGE_DAYS: i32 = 90;

/// Prices in USD per million tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    /// The price of a write with the 5-minute cache lifetime; defaults to `input` if the entry has none.
    #[serde(default)]
    pub cache_write: Option<f64>,
    /// The price of a write with the 1-hour cache lifetime; defaults to `cache_write` if the entry has none.
    #[serde(default)]
    pub cache_write_1h: Option<f64>,
    /// Defaults to `input` if the entry has none.
    #[serde(default)]
    pub cache_read: Option<f64>,
    /// Different prices for requests whose prompt is longer than a threshold.
    #[serde(default)]
    pub above: Option<Tier>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub checked: Option<String>,
    /// The vendor's price list no longer names the model: the price is the last published one and
    /// its check date does not age.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlisted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier {
    pub over_tokens: u64,
    pub input: f64,
    pub output: f64,
    #[serde(default)]
    pub cache_write: Option<f64>,
    /// Defaults to the tier's `cache_write` if the tier has none.
    #[serde(default)]
    pub cache_write_1h: Option<f64>,
    #[serde(default)]
    pub cache_read: Option<f64>,
}

/// The prices one request pays per token class, in USD per million tokens (the tier already chosen).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    /// Writes with the 5-minute cache lifetime.
    pub cache_write: f64,
    /// Writes with the 1-hour cache lifetime.
    pub cache_write_1h: f64,
    pub cache_read: f64,
}

impl Rates {
    /// The cache write of `usage` in USD times a million: its 1-hour part at the 1-hour price, the
    /// rest at the 5-minute price.
    pub(crate) fn cache_write_cost(&self, usage: &Usage) -> f64 {
        let long = usage.cache_write_1h.min(usage.cache_write);
        (usage.cache_write - long) as f64 * self.cache_write + long as f64 * self.cache_write_1h
    }
}

/// Where a request's cost comes from.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RequestCost {
    pub usd: f64,
    /// `true` if the client reported the cost, `false` if it was computed.
    pub measured: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PriceTable {
    entries: BTreeMap<String, Price>,
    /// Context windows in tokens, apart from the prices: an entry for one does not touch the other.
    windows: BTreeMap<String, u64>,
}

/// `Claude-Sonnet-4.6` and `claude-sonnet-4-6` name the same model.
pub(crate) fn normalize(model: &str) -> String {
    model.trim().to_lowercase().replace('.', "-")
}

/// The entry of the longest key that is a prefix of the model id.
fn longest_prefix<'a, T>(
    table: &'a BTreeMap<String, T>,
    model: &str,
) -> Option<(&'a String, &'a T)> {
    let model = normalize(model);
    table
        .iter()
        .filter(|(prefix, _)| model.starts_with(prefix.as_str()))
        .max_by_key(|(prefix, _)| prefix.len())
}

/// Whether what follows the matched key names another version: `-` and a number of one to three
/// digits, then the end or `-` (`-9`, `-9-20261212`). A date has more digits; `-0` is the first
/// version of its family (`claude-opus-4-0` is `claude-opus-4`).
fn names_another_version(rest: &str) -> bool {
    let Some(rest) = rest.strip_prefix('-') else {
        return false;
    };
    let number = rest.split('-').next().unwrap_or_default();
    (1..=3).contains(&number.len()) && number != "0" && number.bytes().all(|b| b.is_ascii_digit())
}

/// The entry a model is priced with and how it was found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PriceMatch<'a> {
    /// The key of the entry, as the table stores it (lowercase, `-` for `.`).
    pub key: &'a str,
    pub price: &'a Price,
    /// The entry is the price of another version of the model; prices are not guessed for the
    /// model's own, so reports say which key was used.
    pub other_version: bool,
}

impl PriceTable {
    pub fn bundled() -> PriceTable {
        let windows =
            PriceTable::parse(BUNDLED_WINDOWS).expect("the bundled window table is valid");
        PriceTable::parse(BUNDLED)
            .expect("the bundled price table is valid")
            .with_overrides(windows)
    }

    pub fn parse(text: &str) -> Result<PriceTable, String> {
        let raw: BTreeMap<String, Value> = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut table = PriceTable::default();
        for (key, value) in raw {
            if key.starts_with('_') {
                continue;
            }
            if let Some(window) = value.get(WINDOW_FIELD) {
                let tokens = window.as_u64().filter(|w| *w > 0).ok_or_else(|| {
                    format!("price `{key}`: `{WINDOW_FIELD}` must be a positive number of tokens")
                })?;
                table.windows.insert(normalize(&key), tokens);
                if !PRICE_FIELDS.iter().any(|f| value.get(f).is_some()) {
                    continue;
                }
            }
            let price: Price =
                serde_json::from_value(value).map_err(|e| format!("price `{key}`: {e}"))?;
            table.entries.insert(normalize(&key), price);
        }
        Ok(table)
    }

    /// Prices and windows of `other` replace those with the same key.
    pub fn with_overrides(mut self, other: PriceTable) -> PriceTable {
        self.entries.extend(other.entries);
        self.windows.extend(other.windows);
        self
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// An error that says how to refresh the table if the oldest check date of a listed entry is
    /// more than 90 days before `today`, or if a listed entry has no readable check date.
    pub fn check_age(&self, today: Date) -> Result<(), String> {
        let mut oldest: Option<(Date, &str)> = None;
        for (key, price) in self.entries.iter().filter(|(_, p)| !p.unlisted) {
            let checked: Date = price
                .checked
                .as_deref()
                .and_then(|d| d.parse().ok())
                .ok_or_else(|| format!("price `{key}` has no check date (YYYY-MM-DD)"))?;
            if oldest.is_none_or(|(date, _)| checked < date) {
                oldest = Some((checked, key));
            }
        }
        match oldest {
            Some((date, key)) if (today - date).get_days() > MAX_CHECK_AGE_DAYS => Err(format!(
                "the price of `{key}` was last checked on {date}, more than {MAX_CHECK_AGE_DAYS} \
                 days before {today}. To refresh: compare every entry of \
                 crates/agentlens-core/assets/prices.json with its `source` page, correct changed \
                 prices and set `checked` to today; give a model the page no longer names \
                 `\"unlisted\": true` instead; update the date in \
                 docs/guide/measured-and-estimated.md."
            )),
            _ => Ok(()),
        }
    }

    /// The entry with the longest key that is a prefix of the model id.
    pub fn lookup(&self, model: &str) -> Option<&Price> {
        self.lookup_match(model).map(|m| m.price)
    }

    /// Like [`PriceTable::lookup`], with the key of the entry and whether it belongs to another
    /// version than the model.
    pub fn lookup_match(&self, model: &str) -> Option<PriceMatch<'_>> {
        longest_prefix(&self.entries, model).map(|(key, price)| PriceMatch {
            key,
            price,
            other_version: names_another_version(&normalize(model)[key.len()..]),
        })
    }

    /// The context window in tokens of the longest key that is a prefix of the model id.
    pub fn window(&self, model: &str) -> Option<u64> {
        longest_prefix(&self.windows, model).map(|(_, w)| *w)
    }

    /// The prices per token class (USD per million) that a request of `model` with `total_input`
    /// tokens of input pays; `None` if the model has no price.
    pub fn rates(&self, model: &str, total_input: u64) -> Option<Rates> {
        let p = self.lookup(model)?;
        let (input, output, write, write_1h, read) = match &p.above {
            Some(t) if total_input > t.over_tokens => (
                t.input,
                t.output,
                t.cache_write,
                t.cache_write_1h,
                t.cache_read,
            ),
            _ => (
                p.input,
                p.output,
                p.cache_write,
                p.cache_write_1h,
                p.cache_read,
            ),
        };
        let cache_write = write.unwrap_or(input);
        Some(Rates {
            input,
            output,
            cache_write,
            cache_write_1h: write_1h.unwrap_or(cache_write),
            cache_read: read.unwrap_or(input),
        })
    }

    /// Cost computed from the table; `None` if the model has no price.
    pub fn compute(&self, model: &str, usage: &Usage) -> Option<f64> {
        let r = self.rates(model, usage.total_input())?;
        let per_million = usage.input as f64 * r.input
            + r.cache_write_cost(usage)
            + usage.cache_read as f64 * r.cache_read
            + usage.output as f64 * r.output;
        Some(per_million / 1_000_000.0)
    }

    /// The reported cost if there is one, otherwise the computed one.
    pub fn cost(&self, usage: &Usage) -> Option<RequestCost> {
        if let Some(usd) = usage.cost_usd {
            return Some(RequestCost {
                usd,
                measured: true,
            });
        }
        let usd = self.compute(usage.model.as_deref()?, usage)?;
        Some(RequestCost {
            usd,
            measured: false,
        })
    }
}

/// `<config home>/agentlens/prices.json`
pub fn user_file(env: &Env) -> PathBuf {
    config_home(env).join("agentlens").join("prices.json")
}

/// The bundled table plus the overrides from `file`, or from the default user
/// file if it exists and no file is given.
pub fn load(env: &Env, file: Option<&Path>) -> Result<PriceTable, String> {
    let table = PriceTable::bundled();
    let path = match file {
        Some(f) => f.to_path_buf(),
        None => {
            let default = user_file(env);
            if !default.is_file() {
                return Ok(table);
            }
            default
        }
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let overrides = PriceTable::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(table.with_overrides(overrides))
}

/// Like [`load`], but never fails: for an analysis that only ranks by price (advice), a broken or
/// unreadable price file falls back to the bundled table, with a warning that names the file and the error.
pub fn load_or_bundled(env: &Env, file: Option<&Path>) -> (PriceTable, Option<String>) {
    match load(env, file) {
        Ok(table) => (table, None),
        Err(e) => (
            PriceTable::bundled(),
            Some(format!(
                "cannot load prices: {e}; the bundled prices are used"
            )),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(model: &str, input: u64, output: u64, read: u64, write: u64) -> Usage {
        Usage {
            model: Some(model.into()),
            input,
            output,
            cache_read: read,
            cache_write: write,
            ..Usage::default()
        }
    }

    #[test]
    fn bundled_entries_all_have_a_source_and_a_check_date() {
        let t = PriceTable::bundled();
        assert!(t.len() >= 15);
        for (key, p) in &t.entries {
            let src = p.source.as_deref().unwrap_or("");
            assert!(src.starts_with("https://"), "{key} has no source");
            let date = p.checked.as_deref().unwrap_or("");
            assert!(
                date.len() == 10 && date.starts_with("20"),
                "{key} has no check date"
            );
            assert!(
                p.cache_read.is_some() && p.cache_write.is_some(),
                "{key} lacks cache prices"
            );
        }
    }

    /// A listed entry checked on 2026-01-10, a newer one and an older unlisted one.
    fn checked_table() -> PriceTable {
        PriceTable::parse(
            r#"{"newer":{"input":1,"output":1,"checked":"2026-03-01"},
                "oldest":{"input":1,"output":1,"checked":"2026-01-10"},
                "gone":{"input":1,"output":1,"checked":"2024-01-01","unlisted":true}}"#,
        )
        .unwrap()
    }

    #[test]
    fn a_check_date_of_90_days_passes_and_an_unlisted_entry_does_not_count() {
        let today = jiff::civil::date(2026, 4, 10);
        assert_eq!(checked_table().check_age(today), Ok(()));
    }

    #[test]
    fn a_check_date_of_91_days_fails_and_says_how_to_refresh() {
        let message = checked_table()
            .check_age(jiff::civil::date(2026, 4, 11))
            .unwrap_err();
        assert!(
            message.starts_with("the price of `oldest` was last checked on 2026-01-10"),
            "{message}"
        );
        assert!(message.contains("To refresh:"), "{message}");
    }

    #[test]
    fn a_listed_entry_without_a_readable_check_date_fails_the_age_check() {
        for entry in [
            r#"{"input":1,"output":1}"#,
            r#"{"input":1,"output":1,"checked":"soon"}"#,
        ] {
            let t = PriceTable::parse(&format!(r#"{{"m":{entry}}}"#)).unwrap();
            let message = t.check_age(jiff::civil::date(2026, 1, 1)).unwrap_err();
            assert_eq!(message, "price `m` has no check date (YYYY-MM-DD)");
        }
    }

    #[test]
    fn the_guide_names_the_oldest_check_date_of_the_listed_entries() {
        let guide = include_str!("../../../docs/guide/measured-and-estimated.md");
        let oldest = PriceTable::bundled()
            .entries
            .into_values()
            .filter(|p| !p.unlisted)
            .filter_map(|p| p.checked)
            .min()
            .unwrap();
        assert!(guide.contains(&format!("checked on {oldest}")), "{oldest}");
    }

    #[test]
    fn bundled_windows_all_have_a_source_and_a_check_date() {
        let raw: BTreeMap<String, Value> = serde_json::from_str(BUNDLED_WINDOWS).unwrap();
        let mut listed = 0;
        for (key, v) in raw.iter().filter(|(k, _)| !k.starts_with('_')) {
            let text = |field: &str| v.get(field).and_then(Value::as_str).unwrap_or("");
            assert!(
                text("source").starts_with("https://"),
                "{key} has no source"
            );
            assert!(text("checked").starts_with("20"), "{key} has no check date");
            listed += 1;
        }
        let t = PriceTable::bundled();
        assert_eq!(t.windows.len(), listed);
        assert!(
            !t.windows.contains_key("claude-"),
            "no entry for every model"
        );
    }

    #[test]
    fn bundled_windows_are_per_model() {
        let t = PriceTable::bundled();
        for (model, window) in [
            ("claude-opus-4-6", 1_000_000),
            ("claude-opus-4-8", 1_000_000),
            ("claude-opus-5-6", 1_000_000),
            ("claude-sonnet-4.6", 1_000_000),
            ("claude-sonnet-5-5", 1_000_000),
            ("claude-haiku-5-5", 1_000_000),
            ("claude-fable-5-2", 1_000_000),
            ("claude-mythos-5", 1_000_000),
            ("claude-opus-4-5-20251101", 200_000),
            ("claude-opus-4-1", 200_000),
            ("claude-opus-4-20250514", 200_000),
            ("claude-sonnet-4-5", 200_000),
            ("claude-sonnet-4-20250514", 200_000),
            ("claude-haiku-4-5", 200_000),
        ] {
            assert_eq!(t.window(model), Some(window), "{model}");
        }
        for model in ["claude-test-1", "claude-3-5-haiku", "gpt-5"] {
            assert_eq!(t.window(model), None, "{model}");
        }
    }

    #[test]
    fn a_user_file_sets_and_adds_windows_without_touching_prices() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::for_home(dir.path());
        let file = user_file(&env);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            r#"{"claude-sonnet-4-5": {"context_window": 1000000},
                "My.Model": {"context_window": 128000},
                "claude-opus-4-8": {"input": 1, "output": 2, "context_window": 300000},
                "claude-haiku-4-5": {"input": 9, "output": 9}}"#,
        )
        .unwrap();
        let t = load(&env, None).unwrap();
        let bundled = PriceTable::bundled();
        // A window alone keeps the bundled prices.
        assert_eq!(t.window("claude-sonnet-4-5"), Some(1_000_000));
        assert_eq!(
            t.lookup("claude-sonnet-4-5"),
            bundled.lookup("claude-sonnet-4-5")
        );
        // A model without a price gets a window and stays unpriced.
        assert_eq!(t.window("my-model-v2"), Some(128_000));
        assert!(t.lookup("my-model-v2").is_none());
        // An entry with prices and a window sets both.
        assert_eq!(t.window("claude-opus-4-8"), Some(300_000));
        assert_eq!(t.lookup("claude-opus-4-8").unwrap().input, 1.0);
        // An entry without the field leaves the bundled window.
        assert_eq!(t.window("claude-haiku-4-5"), Some(200_000));
        assert_eq!(t.lookup("claude-haiku-4-5").unwrap().input, 9.0);
    }

    #[test]
    fn a_broken_window_is_a_warning_with_the_bundled_tables() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::for_home(dir.path());
        let file = user_file(&env);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        for value in [r#""1M""#, "0", "-1", "1.5", "null"] {
            std::fs::write(&file, format!(r#"{{"m": {{"context_window": {value}}}}}"#)).unwrap();
            let (t, w) = load_or_bundled(&env, None);
            assert_eq!(t, PriceTable::bundled(), "{value}");
            assert!(w.unwrap().contains("context_window"), "{value}");
        }
        // Prices that are incomplete stay an error, with or without a window.
        assert!(PriceTable::parse(r#"{"m":{"input":1,"context_window":5}}"#).is_err());
        assert!(PriceTable::parse(r#"{"m":{}}"#).is_err());
    }

    #[test]
    fn longest_prefix_wins_and_dots_equal_dashes() {
        let t = PriceTable::bundled();
        assert_eq!(
            t.lookup("claude-fable-5-1-20261001").unwrap().cache_read,
            Some(0.25)
        );
        assert_eq!(t.lookup("claude-fable-5").unwrap().cache_read, Some(1.0));
        assert_eq!(t.lookup("Claude-Sonnet-4.6").unwrap().input, 3.0);
        assert_eq!(t.lookup("claude-opus-4-5-x").unwrap().output, 25.0);
        assert!(t.lookup("gpt-5").is_none(), "unknown models are unpriced");
    }

    /// Not the bundled table: a refresh of it would change what these ids match.
    fn two_versions() -> PriceTable {
        PriceTable::parse(
            r#"{"claude-opus-5":{"input":5,"output":25},
                "claude-opus-5-5":{"input":4,"output":20},
                "claude-opus-4":{"input":15,"output":75}}"#,
        )
        .unwrap()
    }

    fn matched(t: &PriceTable, model: &str) -> (String, bool) {
        let m = t.lookup_match(model).unwrap();
        (m.key.to_owned(), m.other_version)
    }

    #[test]
    fn a_version_without_an_entry_takes_the_family_price_and_says_so() {
        let t = two_versions();
        assert_eq!(t.lookup("claude-opus-5-9"), t.lookup("claude-opus-5"));
        for model in [
            "claude-opus-5-9",
            "Claude-Opus-5.9",
            "claude-opus-5-9-20261212",
            "claude-opus-5-12",
            "claude-opus-5-123",
            "claude-opus-5-9-fast",
        ] {
            assert_eq!(
                matched(&t, model),
                ("claude-opus-5".into(), true),
                "{model}"
            );
        }
        assert!(t.lookup_match("gpt-5").is_none());
    }

    #[test]
    fn an_exact_match_a_date_a_word_suffix_and_version_zero_are_not_marked() {
        let t = two_versions();
        for (model, key) in [
            ("claude-opus-5", "claude-opus-5"),
            ("claude-opus-5-5", "claude-opus-5-5"),
            ("claude-opus-5-5-20261212", "claude-opus-5-5"),
            ("claude-opus-5-20251101", "claude-opus-5"),
            ("claude-opus-5-1234", "claude-opus-5"),
            ("claude-opus-5-latest", "claude-opus-5"),
            ("claude-opus-5-fast", "claude-opus-5"),
            ("claude-opus-5[1m]", "claude-opus-5"),
            ("claude-opus-5@20251101", "claude-opus-5"),
            ("claude-opus-4-0", "claude-opus-4"),
            ("claude-opus-4-0-20250514", "claude-opus-4"),
            ("claude-opus-5-", "claude-opus-5"),
            ("claude-opus-52", "claude-opus-5"),
        ] {
            assert_eq!(matched(&t, model), (key.into(), false), "{model}");
        }
    }

    #[test]
    fn a_key_of_the_user_file_extends_the_table_and_is_marked_by_the_same_rule() {
        let user = PriceTable::parse(r#"{"My.Model-2":{"input":1,"output":1}}"#).unwrap();
        let t = two_versions().with_overrides(user);
        assert_eq!(matched(&t, "my-model-2"), ("my-model-2".into(), false));
        assert_eq!(matched(&t, "my-model-2-1"), ("my-model-2".into(), true));
    }

    #[test]
    fn current_models_have_their_own_prices() {
        let t = PriceTable::bundled();
        // Model id, then input, output, 5-minute cache write and cache read per MTok.
        for (model, input, output, write, read) in [
            ("claude-fable-5-2", 8.0, 40.0, 10.0, 0.2),
            ("claude-mythos-5-2", 8.0, 40.0, 10.0, 0.2),
            ("claude-opus-5-6", 4.0, 20.0, 5.0, 0.2),
            ("claude-sonnet-5-6", 2.0, 10.0, 2.5, 0.1),
        ] {
            for id in [model.to_string(), format!("{model}-20261201")] {
                let p = t.lookup(&id).unwrap();
                assert_eq!(
                    (p.input, p.output, p.cache_write, p.cache_read),
                    (input, output, Some(write), Some(read)),
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn cost_is_computed_per_token_class() {
        let t = PriceTable::bundled();
        // Sonnet 5.5: $2 in, $10 out, $2.50 cache write, $0.10 cache read per MTok.
        let u = usage("claude-sonnet-5-5", 1_000_000, 100_000, 2_000_000, 400_000);
        let c = t.compute("claude-sonnet-5-5", &u).unwrap();
        assert!((c - (2.0 + 1.0 + 0.2 + 1.0)).abs() < 1e-9, "{c}");
    }

    #[test]
    fn long_prompts_use_the_higher_tier() {
        let t = PriceTable::bundled();
        let short = usage("claude-haiku-5-5", 100_000, 1_000_000, 0, 0);
        let long = usage("claude-haiku-5-5", 100_001, 1_000_000, 0, 0);
        assert!((t.compute("claude-haiku-5-5", &short).unwrap() - (0.01 + 0.5)).abs() < 1e-9);
        let c = t.compute("claude-haiku-5-5", &long).unwrap();
        assert!((c - (100_001.0 * 0.5 / 1e6 + 2.5)).abs() < 1e-9, "{c}");
    }

    #[test]
    fn the_one_hour_part_of_a_cache_write_has_its_own_price() {
        let t = PriceTable::bundled();
        let cost = |write_1h| {
            let mut u = usage("claude-opus-4-8", 0, 0, 0, 20_000);
            u.cache_write_1h = write_1h;
            t.compute("claude-opus-4-8", &u).unwrap()
        };
        // Opus 4.8: $6.25 (5 minutes) and $10 (1 hour) per MTok.
        assert!((cost(0) - 0.125).abs() < 1e-12);
        assert!((cost(18_000) - (2_000.0 * 6.25 + 18_000.0 * 10.0) / 1e6).abs() < 1e-12);
        // A 1-hour part larger than the write counts as the whole write, no more.
        assert!((cost(30_000) - 0.2).abs() < 1e-12);
    }

    #[test]
    fn the_tier_has_its_own_one_hour_price() {
        let t = PriceTable::bundled();
        let mut u = usage("claude-haiku-5-5", 0, 0, 0, 200_000);
        u.cache_write_1h = 200_000;
        assert!((t.compute("claude-haiku-5-5", &u).unwrap() - 0.2).abs() < 1e-12);
        u.cache_write = 100_000;
        u.cache_write_1h = 100_000;
        assert!((t.compute("claude-haiku-5-5", &u).unwrap() - 0.02).abs() < 1e-12);
    }

    #[test]
    fn without_a_one_hour_price_the_five_minute_price_applies() {
        // A user file written before the field existed; the tier does not take over the base 1-hour price.
        let t = PriceTable::parse(
            r#"{"a":{"input":1,"output":1,"cache_write":2},
                "b":{"input":1,"output":1},
                "c":{"input":1,"output":1,"cache_write":2,"cache_write_1h":9,
                     "above":{"over_tokens":10,"input":1,"output":1,"cache_write":3}}}"#,
        )
        .unwrap();
        let cost = |model| {
            let mut u = usage(model, 0, 0, 0, 1_000_000);
            u.cache_write_1h = 1_000_000;
            t.compute(model, &u).unwrap()
        };
        assert_eq!((cost("a"), cost("b"), cost("c")), (2.0, 1.0, 3.0));
    }

    #[test]
    fn bundled_one_hour_prices_are_twice_the_input_price() {
        let t = PriceTable::bundled();
        for (key, p) in &t.entries {
            // The vendor's page no longer lists Haiku 3.5, so it has no checked 1-hour price.
            if key == "claude-haiku-3-5" {
                assert_eq!(p.cache_write_1h, None);
                continue;
            }
            assert_eq!(p.cache_write_1h, Some(2.0 * p.input), "{key}");
            if let Some(tier) = &p.above {
                assert_eq!(tier.cache_write_1h, Some(2.0 * tier.input), "{key}");
            }
        }
    }

    #[test]
    fn reported_cost_wins_and_is_measured() {
        let t = PriceTable::bundled();
        let mut u = usage("claude-sonnet-5-5", 1_000_000, 0, 0, 0);
        assert_eq!(
            t.cost(&u),
            Some(RequestCost {
                usd: 2.0,
                measured: false
            })
        );
        u.cost_usd = Some(0.5);
        assert_eq!(
            t.cost(&u),
            Some(RequestCost {
                usd: 0.5,
                measured: true
            })
        );
        let unknown = usage("mystery", 10, 10, 0, 0);
        assert_eq!(t.cost(&unknown), None);
    }

    #[test]
    fn load_or_bundled_falls_back_to_the_bundled_table_with_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::for_home(dir.path());
        // No user file: the bundled table, no warning.
        let (t, w) = load_or_bundled(&env, None);
        assert_eq!((t.len(), w), (PriceTable::bundled().len(), None));

        let file = user_file(&env);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ nope").unwrap();
        assert!(load(&env, None).is_err(), "load itself still fails");
        let (t, w) = load_or_bundled(&env, None);
        assert_eq!(t.len(), PriceTable::bundled().len());
        let w = w.expect("a warning");
        assert!(w.starts_with("cannot load prices: "), "{w}");
        assert!(
            w.contains(&file.display().to_string()),
            "names the file: {w}"
        );
        assert!(w.ends_with("; the bundled prices are used"), "{w}");

        // An unreadable file (a directory) as well.
        let (_, w) = load_or_bundled(&env, Some(dir.path()));
        assert!(w.is_some());
    }

    #[test]
    fn user_file_overrides_and_extends() {
        let user = PriceTable::parse(
            r#"{"_note":"x","claude-sonnet-5-5":{"input":1,"output":1},"my-model":{"input":3,"output":6,"cache_read":0.3}}"#,
        )
        .unwrap();
        let t = PriceTable::bundled().with_overrides(user);
        let u = usage("claude-sonnet-5-5", 1_000_000, 1_000_000, 0, 0);
        assert!((t.compute("claude-sonnet-5-5", &u).unwrap() - 2.0).abs() < 1e-9);
        let m = usage("my-model-v2", 1_000_000, 0, 1_000_000, 1_000_000);
        // cache_write falls back to the input price.
        assert!((t.compute("my-model-v2", &m).unwrap() - (3.0 + 0.3 + 3.0)).abs() < 1e-9);
        assert!(PriceTable::parse("{ nope").is_err());
        assert!(PriceTable::parse(r#"{"x":{"input":"a"}}"#).is_err());
    }
}
