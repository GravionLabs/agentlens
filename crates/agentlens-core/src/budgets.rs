//! The budgets of the user: how much a day, a week or a month may cost.
//!
//! AgentLens only reads the file, it never creates or changes it. Unlike a client file it is written
//! by hand, so everything unexpected in it is an error: a misspelled `project` that is skipped would
//! silently widen a budget to everything.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::env::Env;
use crate::inventory::config_home;
use crate::model::Source;

/// The `warn_at_percent` of a budget that states none.
pub const DEFAULT_WARN_AT_PERCENT: f64 = 80.0;

/// The calendar window a budget starts anew in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BudgetPer {
    Day,
    /// Starts on Monday.
    Week,
    Month,
}

impl BudgetPer {
    /// The name in the file and in reports.
    pub fn id(self) -> &'static str {
        match self {
            BudgetPer::Day => "day",
            BudgetPer::Week => "week",
            BudgetPer::Month => "month",
        }
    }
}

/// One checked entry of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Budget {
    /// The name of the entry, else one made of the window, the source and the project.
    pub name: String,
    /// Above 0.
    pub amount_usd: f64,
    pub per: BudgetPer,
    /// Only the sessions of this source.
    pub source: Option<Source>,
    /// Only the sessions in this directory (absolute) or below it, as `--project` selects them.
    pub project: Option<PathBuf>,
    /// Above 0, at most 100.
    pub warn_at_percent: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    budgets: Vec<RawBudget>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBudget {
    name: Option<String>,
    amount_usd: f64,
    per: BudgetPer,
    source: Option<String>,
    project: Option<PathBuf>,
    warn_at_percent: Option<f64>,
}

impl RawBudget {
    fn check(self) -> Result<Budget, String> {
        if !(self.amount_usd.is_finite() && self.amount_usd > 0.0) {
            return Err(format!(
                "`amount_usd` must be a number above 0, not {}",
                self.amount_usd
            ));
        }
        let warn_at_percent = self.warn_at_percent.unwrap_or(DEFAULT_WARN_AT_PERCENT);
        if !(warn_at_percent > 0.0 && warn_at_percent <= 100.0) {
            return Err(format!(
                "`warn_at_percent` must be above 0 and at most 100, not {warn_at_percent}"
            ));
        }
        let source = self
            .source
            .map(|id| Source::from_id(&id).ok_or_else(|| format!("unknown source `{id}`")))
            .transpose()?;
        if let Some(project) = self.project.as_deref().filter(|p| !p.is_absolute()) {
            return Err(format!(
                "`project` must be an absolute path, not `{}`",
                project.display()
            ));
        }
        let name = self
            .name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| default_name(self.per, source, self.project.as_deref()));
        Ok(Budget {
            name,
            amount_usd: self.amount_usd,
            per: self.per,
            source,
            project: self.project,
            warn_at_percent,
        })
    }
}

/// `month`, `day claude-code`, `week opencode /work/demo`
fn default_name(per: BudgetPer, source: Option<Source>, project: Option<&Path>) -> String {
    let mut name = per.id().to_owned();
    if let Some(source) = source {
        name = format!("{name} {}", source.id());
    }
    if let Some(project) = project {
        name = format!("{name} {}", project.display());
    }
    name
}

/// The budgets of the text of a budgets file, in its order. An error about the value of a budget
/// starts with its position, counted from 1.
pub fn parse(text: &str) -> Result<Vec<Budget>, String> {
    let raw: RawFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
    raw.budgets
        .into_iter()
        .enumerate()
        .map(|(i, b)| b.check().map_err(|e| format!("budget {}: {e}", i + 1)))
        .collect()
}

/// `<config home>/agentlens/budgets.json`
pub fn user_file(env: &Env) -> PathBuf {
    config_home(env).join("agentlens").join("budgets.json")
}

/// The budgets of the user file; none if there is no file. Errors name the file.
pub fn load(env: &Env) -> Result<Vec<Budget>, String> {
    let path = user_file(env);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An absolute path on the system the test runs on, as a JSON string can hold it.
    const PROJECT: &str = if cfg!(windows) {
        "C:/work/webshop"
    } else {
        "/work/webshop"
    };

    #[test]
    fn a_full_entry_keeps_its_values() {
        let text = format!(
            r#"{{"budgets": [{{"name": "webshop", "amount_usd": 10, "per": "day",
                "source": "claude-code", "project": "{PROJECT}", "warn_at_percent": 70}}]}}"#
        );
        assert_eq!(
            parse(&text).unwrap(),
            [Budget {
                name: "webshop".into(),
                amount_usd: 10.0,
                per: BudgetPer::Day,
                source: Some(Source::ClaudeCode),
                project: Some(PROJECT.into()),
                warn_at_percent: 70.0,
            }]
        );
    }

    #[test]
    fn an_entry_without_options_warns_at_80_percent_of_everything() {
        let budgets = parse(r#"{"budgets": [{"amount_usd": 0.5, "per": "month"}]}"#).unwrap();
        assert_eq!(
            budgets,
            [Budget {
                name: "month".into(),
                amount_usd: 0.5,
                per: BudgetPer::Month,
                source: None,
                project: None,
                warn_at_percent: 80.0,
            }]
        );
    }

    #[test]
    fn a_missing_or_blank_name_is_made_of_window_source_and_project() {
        let text = format!(
            r#"{{"budgets": [
                {{"amount_usd": 1, "per": "day", "source": "opencode"}},
                {{"amount_usd": 1, "per": "week", "project": "{PROJECT}"}},
                {{"name": " ", "amount_usd": 1, "per": "month", "source": "copilot-cli", "project": "{PROJECT}"}}
            ]}}"#
        );
        let names: Vec<String> = parse(&text).unwrap().into_iter().map(|b| b.name).collect();
        assert_eq!(
            names,
            [
                "day opencode".to_owned(),
                format!("week {PROJECT}"),
                format!("month copilot-cli {PROJECT}"),
            ]
        );
    }

    #[test]
    fn an_empty_list_has_no_budgets() {
        assert_eq!(parse(r#"{"budgets": []}"#).unwrap(), []);
    }

    #[test]
    fn a_wrong_file_is_an_error_that_names_the_problem() {
        for (text, problem) in [
            ("", "EOF"),
            ("{budgets", "key must be a string"),
            ("{}", "missing field `budgets`"),
            (r#"{"budgets": [], "budget": []}"#, "unknown field `budget`"),
            (
                r#"{"budgets": [{"amount_usd": 1, "per": "day", "projct": "/work"}]}"#,
                "unknown field `projct`",
            ),
            (
                r#"{"budgets": [{"per": "day"}]}"#,
                "missing field `amount_usd`",
            ),
            (r#"{"budgets": [{"amount_usd": 1}]}"#, "missing field `per`"),
            (
                r#"{"budgets": [{"amount_usd": 1, "per": "year"}]}"#,
                "unknown variant `year`",
            ),
        ] {
            let err = parse(text).unwrap_err();
            assert!(err.contains(problem), "{text}: {err}");
        }
    }

    #[test]
    fn a_wrong_value_is_an_error_that_names_the_budget_and_the_field() {
        for (fields, problem) in [
            (r#""amount_usd": 0"#, "`amount_usd` must be"),
            (r#""amount_usd": -1"#, "`amount_usd` must be"),
            (
                r#""amount_usd": 1, "warn_at_percent": 0"#,
                "`warn_at_percent` must be",
            ),
            (
                r#""amount_usd": 1, "warn_at_percent": 100.5"#,
                "`warn_at_percent` must be",
            ),
            (
                r#""amount_usd": 1, "source": "claude""#,
                "unknown source `claude`",
            ),
            (
                r#""amount_usd": 1, "project": "work/webshop""#,
                "`project` must be an absolute path, not `work/webshop`",
            ),
            (
                r#""amount_usd": 1, "project": """#,
                "`project` must be an absolute path",
            ),
        ] {
            let text = format!(
                r#"{{"budgets": [{{"amount_usd": 1, "per": "day"}}, {{"per": "day", {fields}}}]}}"#
            );
            let err = parse(&text).unwrap_err();
            assert!(err.starts_with("budget 2: "), "{fields}: {err}");
            assert!(err.contains(problem), "{fields}: {err}");
        }
    }

    #[test]
    fn a_warning_at_100_percent_is_allowed() {
        let text = r#"{"budgets": [{"amount_usd": 1, "per": "day", "warn_at_percent": 100}]}"#;
        assert_eq!(parse(text).unwrap()[0].warn_at_percent, 100.0);
    }

    #[test]
    fn an_unreadable_file_is_an_error_that_names_it() {
        let home = tempfile::tempdir().unwrap();
        let env = Env::for_home(home.path());
        std::fs::create_dir_all(user_file(&env)).unwrap();
        let err = load(&env).unwrap_err();
        assert!(
            err.starts_with(&user_file(&env).display().to_string()),
            "{err}"
        );
    }
}
