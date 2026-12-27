//! The report types of the advice and the weights of the token classes.

use crate::references::Reference;
use crate::tokens::Tokens;
use serde::{Deserialize, Serialize};

/// Without any price the findings are ordered by their saving in tokens, each token class weighted by
/// what it costs next to uncached input on the usual price lists: input 1, cache write 1.25, cache
/// read 0.1.
pub const INPUT_WEIGHT: f64 = 1.0;

pub const CACHE_WRITE_WEIGHT: f64 = 1.25;

pub const CACHE_READ_WEIGHT: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FindingKind {
    /// Installed, but neither loaded nor used through its files in the period.
    UnusedSkills,
    /// Installed and read through its files, but never loaded: the listing is paid, the model never picks it.
    ListedButLoadedByHand,
    /// The descriptions that cost the most in every request.
    CostlyDescriptions,
    /// Loaded in the period but no longer installed.
    UsedButNotInstalled,
    /// Loaded skill bodies that stay in the context for many requests.
    LargeBodies,
    /// The skills after which the work ran on the largest context.
    LargeContext,
    /// MCP servers whose static context is large next to how often their tools were called.
    CostlyMcpServers,
    /// How large the context of the average request is, and how much of the work ran on large contexts.
    ContextSize,
    /// The same failing tool call repeated: every retry sends the whole context again.
    RetryLoops,
    /// Small requests on the costliest model that the next cheaper model, already in use, could have answered.
    ModelMix,
    /// Sessions that carried their context on after the task was done: near the limit without a
    /// compaction, or compacted again and again.
    ContextHygiene,
    /// Work on a large context with almost no subagent requests: reading and research stay in the main context.
    Delegation,
    /// Requests after a pause longer than the cache lifetime: the context was written again, not read.
    CacheExpiry,
    /// Skills whose order of events hints at a problem: loaded twice, loaded without work after, never
    /// picked by the model, or followed by failing work.
    SkillQuality,
    /// Sessions that ran long without progress: many requests, many failing tool calls or one file
    /// rewritten again and again, and no commit or pull request.
    StuckSession,
    /// Sessions of some size that wrote files but ended without a commit or a pull request.
    NoOutcome,
}

impl FindingKind {
    /// What the finding means, in a sentence that does not depend on the numbers.
    pub fn explanation(self) -> &'static str {
        match self {
            FindingKind::UnusedSkills => {
                "Installed skills that were neither loaded nor used through their files in the period. Their name and description are in the context of every request anyway."
            }
            FindingKind::ListedButLoadedByHand => {
                "Installed skills that were never loaded but whose files were read or run, for example a stack skill that another skill opens on instruction. Their name and description are in the context of every request, although the model never picks them from the listing."
            }
            FindingKind::CostlyDescriptions => {
                "The skill descriptions that take the most tokens in every request. A short description is enough to tell when a skill applies."
            }
            FindingKind::UsedButNotInstalled => {
                "Skills that were loaded in the period but are not installed now: renamed, removed, or built into the client or a plugin. References to them can be cleaned up."
            }
            FindingKind::LargeBodies => {
                "Loaded skill bodies that stay in the context and are sent again with every later request until a compaction. A large body that a script or a short note could replace costs this on every use."
            }
            FindingKind::LargeContext => {
                "The skills after which the work ran on the largest context, per request. Follow-on is the activity after a skill, not cost the skill caused: a skill used late in a long session inherits that session's context."
            }
            FindingKind::CostlyMcpServers => {
                "MCP servers put their instructions, tool listing and tool definitions into every request, whether or not a tool is called. Ranked by the static context per tool call; a server that is called a lot is listed as such, the point is the ratio."
            }
            FindingKind::ContextSize => {
                "Every request sends the whole context again, so its size drives the cost far more than the skills do. This is how large the context of a request was on average, how many requests ran on a large context, and which sessions had the largest."
            }
            FindingKind::RetryLoops => {
                "Three or more identical tool calls in a row whose first two failed. Each retry sends the whole context again, and the call fails for the same reason until the cause is fixed."
            }
            FindingKind::ModelMix => {
                "Short answers on a large model cost the same input as long ones. These requests were small (little output, a small context) and ran on the costliest model of the client, although a cheaper model was in use as well."
            }
            FindingKind::ContextHygiene => {
                "Context that is carried on after the task is done is paid on every request. These sessions came near the limit of the context window without a compaction, were compacted again and again instead of starting fresh, or never compacted while their context grew to at least 3 times its early size (with at least 20 requests and a late average of 50,000 tokens)."
            }
            FindingKind::CacheExpiry => {
                "After a pause longer than the cache lifetime the provider's prompt cache expired, and the whole context was written to the cache again at the write price instead of being read at the read price."
            }
            FindingKind::SkillQuality => {
                "Skills with signs of a problem: loaded twice into the same context, loaded by the model without any work following, never picked by the model although listed, or followed by failing work. These are signals from the order of events, not proof."
            }
            FindingKind::StuckSession => {
                "Sessions that ran far longer than the period's usual session without delivering a commit or a pull request, and either had many failing tool calls or rewrote the same file again and again. The signal is a proxy from the order and outcome of tool calls, not proof: the prompts are not read. Every request of such a session sends the whole, growing context again."
            }
            FindingKind::Delegation => {
                "Research and long reads that happen in the main context are carried on every later request; a subagent reads them in its own context and returns a summary. These clients ran many requests on a large context and almost none by subagents. No saving is estimated: what a subagent would have kept out of the main context cannot be counted from the requests."
            }
            FindingKind::NoOutcome => {
                "Sessions that ran many requests and wrote files but ended without a commit or a pull request. The work was not wasted, it was not finished in the session: it has to be picked up again, and the new session pays for the context once more. No saving is estimated."
            }
        }
    }

    /// What can be done about it, in general terms.
    pub fn action(self) -> &'static str {
        match self {
            FindingKind::UnusedSkills => {
                "Remove the skill from the global folder or install it only in the projects that use it. If the client supports it, mark a skill that should only run on request as not automatically invoked in its front matter."
            }
            FindingKind::ListedButLoadedByHand => {
                "Put such a skill below the skill that opens it (as a file in its folder) instead of listing it on its own, or mark it as not automatically invoked in its front matter if the client supports it."
            }
            FindingKind::CostlyDescriptions => {
                "Shorten the description to the trigger conditions; leave how the skill works to its body."
            }
            FindingKind::UsedButNotInstalled => {
                "Check instruction files and prompts that still refer to the skill."
            }
            FindingKind::LargeBodies => {
                "Move deterministic steps into a script that the skill runs, and keep the body to what the model has to decide."
            }
            FindingKind::LargeContext => {
                "Start work such as a release or a pull request in a fresh session instead of at the end of a long one, and clear the context between tasks."
            }
            FindingKind::CostlyMcpServers => {
                "Enable the server only in the projects that need it, or switch it off when it is not in use."
            }
            FindingKind::ContextSize => {
                "Start new work in a fresh session, clear the context between tasks, and delegate exploration and review to subagents, whose context stays separate."
            }
            FindingKind::RetryLoops => {
                "Read the tool error and fix the cause, such as a missing file, a wrong path, a permission or a hook. When a hook failed inside the loop, check the hook configuration first."
            }
            FindingKind::ModelMix => {
                "Pick the model per task (`/model` in Claude Code, the model picker of the other clients) and give subagents a cheaper model."
            }
            FindingKind::ContextHygiene => {
                "Clear the context between tasks (`/clear` in Claude Code, a new session in the other clients), compact before the limit (`/compact`), and keep sessions short."
            }
            FindingKind::CacheExpiry => {
                "Before a long pause, finish the task and start the next one in a fresh session, or compact (`/compact`) so that less has to be written again. Long-idle sessions with a large context are the expensive ones."
            }
            FindingKind::SkillQuality => {
                "Repeat loads: say in the body that the skill is loaded once per task. Misfires: narrow the description to the situations it is for. Only started by /name: mark it as not automatically invoked (Claude Code: `disable-model-invocation: true`), so it leaves the listing. Errors or retry loops after it: check the commands, paths and scripts the skill gives. Compaction soon after: shorten the body or move steps into a script."
            }
            FindingKind::StuckSession => {
                "Start a bug hunt hypothesis-driven (as in a `/diagnose` workflow): the exact error, the reproduction and the expected behavior, before the first change. When the context has grown without a result, stop and restart in a fresh session with what was learned."
            }
            FindingKind::Delegation => {
                "Delegate file searches, log reading and reviews to subagents, and keep the main context for decisions."
            }
            FindingKind::NoOutcome => {
                "State the finish line up front: after the tests pass, commit, push and open a PR; if blocked, stop and report."
            }
        }
    }
}

/// How sure the saving of a finding is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Confidence {
    /// Every number behind the saving was reported by the client (a finding without a saving too).
    #[default]
    Measured,
    /// Some numbers behind the saving were computed from file sizes or heuristics.
    Estimated,
    /// The saving rests on an assumption about how the work could have run instead.
    Inferred,
}

/// What the action of a finding could have saved in the period, not what the finding is about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Impact {
    pub saving: Tokens,
    /// The saving in USD; always computed, never reported. `None` without a price, and for the kinds
    /// that have no saving.
    pub saving_usd: Option<f64>,
    pub confidence: Confidence,
}

impl Impact {
    /// The impact of the kinds whose action saves nothing that can be counted.
    pub(super) fn none() -> Impact {
        Impact {
            saving: Tokens::measured(0),
            saving_usd: None,
            confidence: Confidence::Measured,
        }
    }
}

/// Saved tokens split by token class: what prices a saving, and what weighs it without a price.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Split {
    pub(super) input: f64,
    pub(super) cache_read: f64,
    pub(super) cache_write: f64,
}

impl Split {
    pub(super) fn cache_read(tokens: u64) -> Split {
        Split {
            cache_read: tokens as f64,
            ..Split::default()
        }
    }

    /// The fallback weight: tokens weighted by class.
    pub(super) fn weight(&self) -> f64 {
        self.input * INPUT_WEIGHT
            + self.cache_write * CACHE_WRITE_WEIGHT
            + self.cache_read * CACHE_READ_WEIGHT
    }
}

/// One skill in a finding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    /// The number the finding is about for this skill (see the kind).
    pub tokens: Tokens,
    /// The requests behind it.
    pub requests: u64,
    /// The numbers in words, for a table.
    pub detail: String,
    /// For an unused skill: the installed agents, commands and skills whose files name it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub referenced_by: Vec<Reference>,
    /// For a session (context size): the full session id, which `--session` takes. `name` is the
    /// recognizable label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    /// The place in the order of the findings, 1 for the largest saving.
    #[serde(default)]
    pub rank: u32,
    pub kind: FindingKind,
    pub explanation: String,
    pub action: String,
    /// How many skills the finding is about; `items` may list fewer (the top ones).
    pub count: u32,
    /// What the listed skills cost together, or could save, where that is a sum.
    pub total: Option<Tokens>,
    /// `total` as a share of the baseline cost of all installed skills.
    pub share_of_baseline: Option<f64>,
    /// `total` as a share of all tokens of the period (input, output and cache).
    #[serde(default)]
    pub share_of_total_tokens: Option<f64>,
    pub items: Vec<Item>,
    /// What the finding cannot know.
    pub notes: Vec<String>,
    /// What the finding's action could have saved in the period.
    #[serde(default)]
    pub impact: Impact,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdviceReport {
    pub sessions: u32,
    pub installed_skills: u32,
    /// Baseline cost (name and description in every request) of all installed skills.
    pub baseline_total: Tokens,
    /// All tokens of the period (input, output and cache) that the shares are taken of.
    #[serde(default)]
    pub total_tokens: Tokens,
    pub findings: Vec<Finding>,
}
