export type GlossaryGroup =
  | "Basics"
  | "Context"
  | "Skills"
  | "Cost"
  | "Efficiency"
  | "Flow"
  | "Resources";

export interface GlossaryEntry {
  id: string;
  term: string;
  group: GlossaryGroup;
  /** One sentence, shown as a tooltip. */
  short: string;
  /** Longer explanation for the glossary page. */
  long: string;
}

export const GLOSSARY_GROUPS: GlossaryGroup[] = [
  "Basics",
  "Context",
  "Skills",
  "Cost",
  "Efficiency",
  "Flow",
  "Resources",
];

export const GLOSSARY: GlossaryEntry[] = [
  {
    id: "measured",
    term: "Measured and estimated",
    group: "Basics",
    short: "Measured values come from the client; values with a ~ were computed.",
    long: "A measured value was read from the client's own data, for example the token counts of a response. An estimated value was computed from file sizes, heuristics or the price table and is marked with a tilde (~) and the warning color. “n/a” means the client does not record the value at all.",
  },
  {
    id: "session",
    term: "Session",
    group: "Basics",
    short: "One conversation of a coding agent, from its first to its last event.",
    long: "A session is one conversation with a client such as Claude Code, OpenCode, Copilot CLI or VS Code Copilot. Session time runs from the first to the last event, so idle time is included.",
  },
  {
    id: "request",
    term: "Request",
    group: "Basics",
    short: "One call of the client to the model.",
    long: "Every time the client sends the conversation to the model, that is one request. Everything in the static context is sent again with each one, which is why small items add up.",
  },
  {
    id: "token",
    term: "Tokens",
    group: "Basics",
    short: "The unit models read and write; roughly three quarters of a word.",
    long: "Tokens are the unit in which models read input and write output, and in which usage is billed. Where the client reports no count, AgentLens estimates tokens from the size of the content.",
  },
  {
    id: "source",
    term: "Source",
    group: "Basics",
    short: "The coding agent whose data was read.",
    long: "A source is one supported client: Claude Code, OpenCode, Copilot CLI or VS Code Copilot. Use the source filter at the top to include or exclude them.",
  },
  {
    id: "subagent",
    term: "Subagent",
    group: "Basics",
    short: "An agent that the main agent starts for a sub-task.",
    long: "Subagents work in their own context. Their requests are counted separately from the main agent's, which is why context size only covers main-agent requests.",
  },
  {
    id: "call-tree",
    term: "Call tree",
    group: "Basics",
    short: "Which agent started which in one session.",
    long: "The main agent is the root and every agent run hangs under the run that started it; a forked skill is named by its skill. A node shows its own requests, tokens and cost. A run whose caller is unknown hangs under the main agent and is marked `linked: false`. `agentlens flow --section calls --session ID`, the MCP tool `call_tree`.",
  },
  {
    id: "call-graph",
    term: "Call graph",
    group: "Basics",
    short: "Which agent or skill started which, how often and at what cost, over a period.",
    long: "A node is the main agent or a role (the key of the efficiency roles table). An edge goes from the role that started runs to the role of those runs and carries their count, the sessions it occurred in, and their own requests, tokens and cost (measured and estimated apart). A run whose caller is unknown sits on an edge from the main agent marked `linked: false`. Sorted by cost. `agentlens flow --section calls`, the `calls` field of the MCP tool `flow`.",
  },
  {
    id: "subagent-share",
    term: "Subagent share",
    group: "Cost",
    short: "The part of a session's cost that its subagents caused.",
    long: "Cost of the requests made by subagents divided by the cost of all requests of the session (`cost --by session`). It is n/a when the session has no priced request, because an unknown cost is not zero.",
  },
  {
    id: "role",
    term: "Role",
    group: "Efficiency",
    short: "What a run is for: its forked skill, else its workflow phase, else its agent type.",
    long: "`efficiency` groups the runs by role: the name of a forked skill if there is one, otherwise the workflow phase, otherwise the agent type. The main agent is a row of its own (`main`), and a run that names none of the three is `(unknown)`. The free-text description of a run is never used as a role.",
  },
  {
    id: "first-request-context",
    term: "First request context",
    group: "Efficiency",
    short: "Input, cache read and cache write tokens of a run's first request.",
    long: "The static part every run pays: what the first request of a run sends to the model, cached or not. The roles table shows the mean per run. Next to it, *uncached after first* is the uncached input plus cache write of the later requests, which is what the run read. Both are measured when the requests are.",
  },
  {
    id: "context",
    term: "Static context",
    group: "Context",
    short: "Content the client adds to every request, before you type anything.",
    long: "Tool definitions, instruction files (such as CLAUDE.md or AGENTS.md), agent and skill listings and MCP server instructions. The client sends them with every request, so they cost tokens whether they are used or not.",
  },
  {
    id: "context-size",
    term: "Context size",
    group: "Context",
    short: "Input plus cache tokens of a request: how full the window is.",
    long: "The number of tokens the model received for one request (uncached input plus cache reads and writes). It is measured and only counted for main-agent requests. It grows over a session until the client compacts it.",
  },
  {
    id: "overhead",
    term: "Overhead",
    group: "Context",
    short: "Tokens × the requests that carried them: what an item costs in total.",
    long: "A 500-token instruction file that was sent with 200 requests caused 100,000 tokens of overhead. Overhead shows which static content is expensive because it is large, because it is sent often, or both. It is an estimate. For skills it is baseline + load + carry.",
  },
  {
    id: "owner",
    term: "Owner",
    group: "Context",
    short: "Where the context item comes from, e.g. a file, plugin or MCP server.",
    long: "The file, plugin, MCP server or built-in that provides the item. Group by project to see which project adds how much.",
  },
  {
    id: "kind",
    term: "Kind",
    group: "Context",
    short: "The type of context item.",
    long: "Tool listing and tool definition: the tools the model may call. MCP instructions: text an MCP server adds. Instruction file: CLAUDE.md, AGENTS.md and similar. Agent listing and skill listing: names and descriptions of installed agents and skills.",
  },
  {
    id: "first-request",
    term: "First request",
    group: "Context",
    short: "The first request of a session holds all static context at once.",
    long: "Its size is measured, so it is an upper bound of all static context a session starts with.",
  },
  {
    id: "baseline",
    term: "Baseline",
    group: "Skills",
    short: "Name and description of a skill, sent with every request.",
    long: "Clients list installed skills by name and description in each request so the model knows they exist. That is the baseline: the cost of having the skill installed, even if it is never used.",
  },
  {
    id: "load",
    term: "Load",
    group: "Skills",
    short: "Tokens the skill content added to the context when it was used.",
    long: "When a skill is invoked, its full instructions enter the context once. Load is the size of that content.",
  },
  {
    id: "file-use",
    term: "File use",
    group: "Skills",
    short: "A tool call that read files or ran a script in a skill's folder without loading it.",
    long: "A skill is not only loaded by the client's skill tool or by typing its name: a model also reads its files and runs the scripts in its folder. AgentLens counts those tool calls per installed skill (only the skill name is kept, never the command or the path), and a skill with file uses is not listed as unused. Looking after a skill does not count: listing, printing, copying or committing its files, and editing them, and neither do the file accesses of a session that edits the skill. It is a signal, not proof. Loads are shown in the uses column; file uses are listed next to them.",
  },
  {
    id: "carry",
    term: "Carry",
    group: "Skills",
    short: "Loaded content that is sent again with each later request.",
    long: "Once loaded, the skill text stays in the conversation and is re-sent with every following request until a compaction removes it. Carry is that repeated cost and always an estimate. A period has the carry of its own requests, also when the skill was loaded before it.",
  },
  {
    id: "repeat-load",
    term: "Repeat load",
    group: "Skills",
    short: "A skill the main agent loaded again with no compaction in between.",
    long: "The skill text was already in the context, so a second load puts the body in twice. It is a signal, not proof: the first load may have been out of reach of the model, or the user asked for it again.",
  },
  {
    id: "misfire",
    term: "Misfire",
    group: "Skills",
    short: "A skill the model loaded and then did nothing with before the next user turn.",
    long: "A model-triggered load whose follow-on window ends at a user turn without a tool call or a use of the skill's files. A dispatch to another skill or a compaction counts as work, and a load at the end of a session is undecidable and not counted. It is a signal, not proof.",
  },
  {
    id: "attributed",
    term: "Attributed",
    group: "Skills",
    short: "Tokens of requests the client itself attributes to a skill.",
    long: "Only available from clients that report it (OpenTelemetry). Measured.",
  },
  {
    id: "follow-on",
    term: "Follow-on",
    group: "Skills",
    short: "Tokens used after the skill until the next user turn, skill or compaction.",
    long: "An assumption: everything that happens until something else takes over is attributed to the skill. Use it as a rough guide, not as a measurement.",
  },
  {
    id: "idle-cost",
    term: "Idle cost",
    group: "Context",
    short: "Baseline tokens × requests of an item that was never used.",
    long: "What an installed skill, agent or MCP server costs while it does nothing. “Unknown” means the client reports no data for MCP servers.",
  },
  {
    id: "cost",
    term: "Cost",
    group: "Cost",
    short: "Money as reported by the client, or computed from the price table (~).",
    long: "Reported cost is shown as is. Otherwise the tokens are priced with the price table. Cache writes are priced as 5-minute writes, except the part a client reports as written with the 1-hour lifetime (Claude Code), which is priced at the 1-hour price where the price table has one. Add prices for unknown models to ~/.config/agentlens/prices.json.",
  },
  {
    id: "budget",
    term: "Budget",
    group: "Cost",
    short: "What a day, a week or a month may cost, as set in budgets.json.",
    long: "An amount in USD per calendar day, week (from Monday) or month, for everything or for one source or project, set in ~/.config/agentlens/budgets.json (AgentLens only reads it). It counts the measured and estimated cost of the current window; requests without a price are not in it. “warning” means the share of the amount in warn_at_percent (default 80) is reached, “exceeded” that the amount is. “unknown” means the window has requests and none has a price. The projected cost assumes the window goes on as so far. `agentlens budget`, the MCP tool `budget` and the Cost view show it.",
  },
  {
    id: "delivered",
    term: "Delivered",
    group: "Cost",
    short: "The commits and pull requests a session produced; ~ means read from its tool calls.",
    long: "What a session delivered: its commits and pull requests. Copilot CLI records them in its session store (measured). For Claude Code and OpenCode, and for a Copilot CLI session without store rows, they are the shell calls that ran git commit (not --amend) or gh pr create and did not fail: a lower bound, marked with a tilde, because a commit made by a script or outside the session is not seen. VS Code Copilot and OpenTelemetry record neither: n/a. Only the counts are kept, never a message, hash or title.",
  },
  {
    id: "cost-per-commit",
    term: "Cost per commit",
    group: "Cost",
    short:
      "What the sessions of a row cost per commit (or pull request); ~ means an estimate, n/a means unknown.",
    long: "The whole cost of the row's sessions that end in the period (measured plus estimated) divided by the commits they delivered, and the same per pull request. n/a when there is no commit or no request has a price, never 0. A tilde marks it when a part of the cost is estimated or a count was read from tool calls (a lower bound, so the cost per result is an upper bound). A squash merge and a commit made outside the session are not seen. Shown for the groupings by project, branch, issue and session, not by model. In a row that mixes in VS Code Copilot or OpenTelemetry sessions, the counts leave those sessions out and the cost does not.",
  },
  {
    id: "files-touched",
    term: "Files of a session",
    group: "Flow",
    short: "The distinct files a session wrote and read; ~ means counted from its tool calls.",
    long: "Written: files edited or created (Claude Code Edit, Write, MultiEdit and NotebookEdit; OpenCode edit and write; Copilot CLI edit and create). Read: Claude Code Read, OpenCode read, Copilot CLI view. A file that was read and written counts in both, and paths are compared in full. Copilot CLI also keeps its own list of written files in its session store (measured, and it names the files of apply_patch). Everything else comes from tool calls and is a lower bound, marked with a tilde, because a file changed by a shell command is not seen; reads are always counted from tool calls. VS Code Copilot and OpenTelemetry record neither: n/a. Only the counts are shown, never a path or file content.",
  },
  {
    id: "premium",
    term: "Premium requests",
    group: "Cost",
    short: "A plan allowance of Copilot, not money.",
    long: "Copilot counts requests against a monthly allowance instead of billing tokens. They are shown next to the cost, never added to it.",
  },
  {
    id: "ai-credits",
    term: "AI credits",
    group: "Cost",
    short: "What Copilot CLI charged for a request, as the client recorded it.",
    long: "Copilot CLI records the AI credits of every request (one credit is 1e9 nano units). They are measured, are not USD and are shown next to the cost, never added to it. A request without a recorded value shows nothing, not 0.",
  },
  {
    id: "unpriced",
    term: "Unpriced",
    group: "Cost",
    short: "Requests without a reported or table price.",
    long: "They are left out of totals and shares instead of being counted as free.",
  },
  {
    id: "what-if",
    term: "What if",
    group: "Cost",
    short: "The same tokens priced with another model.",
    long: "Shows what the period would have cost on a different model. “Excluded” requests have no actual price and are left out of both sides.",
  },
  {
    id: "impact",
    term: "Impact",
    group: "Cost",
    short: "What an advice finding could have saved: tokens, ~USD and a confidence.",
    long: "Every advice finding has an impact: its saving in tokens, the saving in USD (always an estimate, computed from the price table) and the confidence of the saving. The findings are ranked by it: by the USD saving, without any price by the tokens weighted by class (input 1, cache write 1.25, cache read 0.1); findings without a saving come last.",
  },
  {
    id: "tip",
    term: "Tip",
    group: "Cost",
    short: "One advice finding that pays most, in one line, with its targets and a ready step.",
    long: "A tip is a view over a finding of the advice: its headline, saving, share of the period's cost and confidence, the general action, and up to three targets (the first items of the finding). Only findings that save at least 0.5% of the period's cost (without any price: of the tokens weighted by class) are tips; the others are counted in below_threshold. Where a client documents the syntax, a target carries a step with the file and the change (Claude Code: disable-model-invocation in the front matter of a skill, the project scope .mcp.json for an MCP server). Tips are computed, never written by a model.",
  },
  {
    id: "verdict",
    term: "Verdict",
    group: "Cost",
    short: "Whether a tip paid off after a change: improved, unchanged, worse or too little data.",
    long: "agentlens tips --changed-at DATE compares the tips of the window before the date with the same findings in the window after it, as the saving per 1,000 requests (so a busier window does not count as worse). Improved: the value dropped by at least 20%, a finding gone after the date included. Worse: it rose by at least 20%. Unchanged: anything between. Too little data: a window has fewer than 50 requests. The per-day values are shown but do not decide. Each target of the tip is resolved (gone from the finding after the date), open (still there) or unknown (not listed, but the finding's items are cut). Tips that appear only after the date are listed as new, without a verdict.",
  },
  {
    id: "saving",
    term: "Saving",
    group: "Cost",
    short: "What a finding's action could have saved in the period, not what the finding is about.",
    long: "For unused skills and costly descriptions the listing tokens that removing or shortening would have saved; for large skill bodies the body above 2,000 tokens times the requests that carried it; for MCP servers their context where none of their tools was called; for the context size the input above each session's first request on requests of at least 200,000 tokens. Findings that know their requests price each with its own model, the others with the period's average price per token class.",
  },
  {
    id: "confidence",
    term: "Confidence",
    group: "Cost",
    short: "How sure a saving is: measured, estimated or inferred.",
    long: "Measured: every number behind the saving came from the client. Estimated: some were computed from file sizes or heuristics. Inferred: the saving rests on an assumption about how the work could have run instead, for example that it could have started in a fresh session.",
  },
  {
    id: "cache-read",
    term: "Cache read",
    group: "Efficiency",
    short: "Input tokens served from the provider's prompt cache, at a lower price.",
    long: "Repeated prefixes of a conversation are cached by the provider. Reading from the cache is much cheaper and faster than sending new input.",
  },
  {
    id: "cache-write",
    term: "Cache write",
    group: "Efficiency",
    short: "Input tokens stored in the cache; priced higher than normal input.",
    long: "The first time content is sent it is written to the cache. Later requests can read it.",
  },
  {
    id: "hit-rate",
    term: "Hit rate",
    group: "Efficiency",
    short: "Cache read ÷ all input tokens. Higher is cheaper.",
    long: "Measured. “n/a” means the client reports no cache tokens.",
  },
  {
    id: "peak",
    term: "Peak",
    group: "Flow",
    short: "The largest context size reached in a session.",
    long: "Measured over the main agent's requests.",
  },
  {
    id: "near-limit",
    term: "Near limit",
    group: "Flow",
    short: "At least 90% of the model's context window.",
    long: "Of the model's context window: the documented window of the model (from the vendor's model overview), or the context_window that ~/.config/agentlens/prices.json gives for it. Without such a window, or if it does not fit the data, of the largest size at which that model was compacted; a model with neither is never flagged.",
  },
  {
    id: "compaction",
    term: "Compaction",
    group: "Flow",
    short: "The client summarizes the conversation to free up the context window.",
    long: "After a compaction, content that was carried along (such as loaded skills) is gone from the context. A session compacted two or more times, one that came near the limit without a compaction, or one that never compacted while its average context grew at least 3 times from the first to the last quarter of its main-agent requests (at least 20 requests, a late average of at least 50,000 tokens), carried its context on after the task was done: the Context hygiene finding lists it, with the average context right before a compaction next to the context at the start, or the early and the late average for a growth.",
  },
  {
    id: "clear",
    term: "Clear",
    group: "Flow",
    short: "The user empties the context and starts afresh (/clear in Claude Code).",
    long: "Claude Code records a /clear and starts a new transcript for it, so the clear is counted as measured at the start of the new session. The other clients record none: there a session counts as a fresh start, estimated, when it began at most 60 seconds after another session of the same client, project and branch ended. Sessions of an unattended queue run on different branches and are not counted.",
  },
  {
    id: "trend",
    term: "Trend",
    group: "Basics",
    short: "The figures of a period next to those of the comparison window, with their change.",
    long: "A trend compares the current period with a comparison window and shows both values and the change between them. A change is “n/a” when either window has no sessions, and the percentage is “n/a” when the earlier value is 0. A change of an estimated value is an estimate.",
  },
  {
    id: "comparison-window",
    term: "Comparison window",
    group: "Basics",
    short:
      "The period a trend compares against, by default the one of the same length right before.",
    long: "Without a choice, the comparison window is the period of the same length right before the current one. If the two periods differ in length, counts are compared per day. The comparison window must not overlap the current period.",
  },
  {
    id: "previous-period",
    term: "Previous period",
    group: "Basics",
    short: "The period of the same length right before the current one.",
    long: "It is the default comparison window of a trend: for the last 7 days, the 7 days before them. A session that runs across the border of the two periods counts in both, each time with the requests of that period.",
  },
  {
    id: "retry-loop",
    term: "Retry loop",
    group: "Flow",
    short: "Three or more identical tool calls in a row whose first two failed.",
    long: "Each retry sends the whole context again and fails for the same reason until the cause is fixed. The Retry loops finding counts the input of the requests that issued the retries, not the first attempt. Calls without a recorded outcome are “unknown” and never counted as errors.",
  },
  {
    id: "model-mix",
    term: "Model mix",
    group: "Cost",
    short:
      "Small requests that ran on the costliest model although a cheaper one was in use as well.",
    long: "A request is small with fewer than 500 output tokens and fewer than 50,000 tokens of input. Per client, the costliest model is the one with the highest list input price among those that ran, the cheaper one the next lower price. The saving is what the same tokens would have cost on the cheaper model (an estimate, inferred), and the finding appears only with at least 20 small requests and a saving of at least 5% of the period's cost. A client whose models have no list price (Copilot CLI, for example) is ranked by the AI credits the client measured per token instead: the costliest model is the one with the highest rate, and the row shows no saving in USD, because credits are not USD (it needs at least 20 small requests whose credits are at least 5% of the client's credits).",
  },
  {
    id: "delegation",
    term: "Delegation",
    group: "Cost",
    short: "Work on a large context with almost no requests made by subagents.",
    long: "Research and long reads in the main context are carried on every later request; a subagent reads them in its own context and returns a summary. The finding appears for Claude Code, OpenCode and Copilot CLI when a client has a subagent share below 5% of its requests and at least 20 main-agent requests with 200,000 tokens of input or more. No saving is estimated.",
  },
  {
    id: "no-outcome",
    term: "No outcome",
    group: "Cost",
    short: "Sessions of some size that wrote files but ended without a commit or a pull request.",
    long: "The finding lists sessions with at least 20 main-agent requests and at least one written file that have no commit and no pull request, largest first, with the share of the period's tokens. It appears with at least 3 such sessions that hold at least 5% of the period's tokens. No saving is estimated: the work was not wasted, it was not finished in the session. The signal is a proxy: commits and pull requests read from tool calls are a lower bound, a commit made by the user or by a later session is not seen, and a session that only explored is listed when it wrote a file. A session is judged by itself. Sessions of VS Code Copilot and OpenTelemetry record neither results nor files and are not judged.",
  },
  {
    id: "cache-expiry",
    term: "Cache expiry",
    group: "Cost",
    short:
      "A request after a pause longer than the cache lifetime, which wrote its context again instead of reading it.",
    long: "The provider keeps a prompt cache entry only for a while after its last use (the TTL). After a longer pause the whole context is written to the cache again at the write price instead of being read at the read price. The Cache expiry finding counts main-agent requests of Anthropic models that came later than the session's TTL after the previous main-agent request and wrote more tokens than they read; the saving is an inferred lower bound. It overlaps with Context size, so the two savings are not additive.",
  },
  {
    id: "skill-quality",
    term: "Skill quality",
    group: "Skills",
    short:
      "Signs in the order of events that a skill misfires, is loaded twice or leads into failing work.",
    long: "The Skill quality finding lists skills whose signals pass a minimum: loaded again into the same context (a repeat load), loaded by the model without any work after it (a misfire: at least 2 and 20% of its model loads), only ever started by the user as /name (at least 3 times, never by the model), followed by failing calls (at least 5, at twice the rate of the rest of its sessions), followed by a retry loop, or followed by a compaction (at least 2 and 25% of its loads). Only loads by the main agent count. These are signals, not proof. The saving covers repeat loads, misfires and the listing of a skill only the user starts; the other signals have none. It can overlap with Costly descriptions and Large skill bodies, so the savings are not additive.",
  },
  {
    id: "stuck-session",
    term: "Stuck session",
    group: "Flow",
    short:
      "A long session without a commit or a pull request that failed or rewrote the same file again and again.",
    long: "The Stuck sessions finding lists sessions without a commit or a pull request that have at least 100 main-agent requests and at least 3 times the period's median per session, and either at least 10 failed tool calls at a rate of 20% of the calls with a known outcome, or one file written at least 5 times. Writes are counted per file, never per region, and nothing of a file is read. The signal is a proxy from the order and outcome of tool calls, not proof. VS Code Copilot and OpenTelemetry sessions are not judged. No saving is estimated; its token share is not additive with Retry loops or Context size.",
  },
  {
    id: "ttl",
    term: "TTL",
    group: "Cost",
    short: "How long the provider keeps a prompt cache entry after its last use.",
    long: "Anthropic's default is 5 minutes; a client can ask for 1 hour. Claude Code reports the tokens written with the 1-hour lifetime, so a session in which any request did is read as 60 minutes; every other session, and every other client, is assumed to have 5 minutes.",
  },
  {
    id: "permission-wait",
    term: "Permission wait",
    group: "Flow",
    short: "Time until a permission prompt was answered.",
    long: "It includes the time the user was away from the keyboard.",
  },
  {
    id: "peak-memory",
    term: "Peak memory",
    group: "Resources",
    short: "The largest sampled memory of a session, group or command, counted as PSS or RSS.",
    long: "Poimen samples the memory of its terminals. PSS (proportional set size) splits memory shared between processes among them; RSS (resident set size) counts shared memory in every process, so it reads higher. A row that holds both kinds says mixed. The real peak can lie between two samples. A peak with a ~ includes a sample that was tied to its session by directory and time.",
  },
  {
    id: "cpu-time",
    term: "CPU time",
    group: "Resources",
    short: "How long the processors worked, estimated from the sampled CPU load.",
    long: "The CPU load of each sample times the sample interval, added up; 200% for ten seconds is twenty seconds of CPU time. It is always an estimate (~). For a command it is a lower bound, because a sample names only the largest processes.",
  },
];

export function glossaryEntry(id: string): GlossaryEntry | undefined {
  return GLOSSARY.find((e) => e.id === id);
}

/** Entries whose term or text contains the query; all entries for an empty query. */
export function searchGlossary(query: string): GlossaryEntry[] {
  const q = query.trim().toLowerCase();
  if (!q) return GLOSSARY;
  return GLOSSARY.filter((e) => `${e.term} ${e.short} ${e.long}`.toLowerCase().includes(q));
}
