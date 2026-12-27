# 0002: Source of model prices

- Status: Accepted (decided by the owner on 2026-10-10; the owner chose the recommended option)
- Context: PBI "model price table and cost per request"

## Context

Clients report cost inconsistently: OpenCode stores a cost per message, Claude Code and GitHub Copilot CLI report tokens only (Copilot reports premium requests instead of money). To show cost per model, project or issue, AgentLens needs per-token prices for the other cases.

Constraints:

- The tool is local and read-only and works offline by default.
- Prices change and differ by plan; a wrong number that looks exact is worse than no number.
- Every value must say whether it was measured (reported by the client) or estimated (computed here).

## Options

1. **Bundled price table** in the repository. Offline and reproducible, but it ages and must be maintained.
2. **LiteLLM price list** fetched at run time or vendored. Broad model coverage, but needs a network connection or a vendored third-party file of unknown accuracy.
3. **User configuration only.** Always the user's own prices, but nothing works out of the box.

## Decision

- **Default: option 1 combined with option 3.** A small bundled table (`crates/agentlens-core/assets/prices.json`) plus an optional user file (`<config home>/agentlens/prices.json`, or `--prices FILE`) whose entries override or extend it. No network access.
- The bundled table only contains prices that were checked against the vendor's published price list. Each entry carries the source URL and the date of the check. Models without a known price stay unpriced and are reported as such; prices are never guessed.
- Cost reported by the client is used as is and marked measured. A cost computed from the table is marked estimated. Prompt-size tiers (a higher price above a prompt length) are supported per entry.
- GitHub Copilot premium requests are a count against a plan allowance. They are carried separately and never converted to money.
- Option 2 is not adopted: it adds a runtime dependency on the network or a vendored file whose accuracy we cannot check.

## Consequences

- Cost is only shown for models in the table, the user file, or where the client reports it; the rest is listed as unpriced.
- Cache write prices assume the 5-minute cache. Clients do not report which cache duration was used, so Claude Code costs that involve 1-hour cache writes are slightly underestimated. (Superseded by the note below.)
- Someone has to refresh the table when vendors change prices; the check date in each entry shows how old it is.

## Note (2026-12-26, #723): 1-hour cache writes

Claude Code reports how many tokens of a cache write used the 1-hour lifetime. A price entry, also a tier, can carry `cache_write_1h`: that part is priced with it and the rest with `cache_write`, the 5-minute price. An entry without `cache_write_1h` prices the whole write at `cache_write`, so an existing user file keeps its result. Bundled entries carry the 1-hour price only where the vendor's price list names it (not Claude Haiku 3.5, which it no longer lists). Sources that do not report the split are priced as 5-minute writes. The advice savings that price written tokens on their own (context size, context hygiene, cache expiry, the period's average price) still use the 5-minute price.

## Note (2026-12-27, #724): a price of another version

A key is a prefix of the model id, so a new version without an entry of its own takes the price of its family (`claude-opus-5-9` that of `claude-opus-5`). The owner decided to keep that price and to say so: the cost report names the model and the key it was priced as, in the command line, the application and the MCP result. An id counts as another version when what follows the key is `-` and a number of one to three digits, followed by the end or `-`, other than `-0`. Only computed costs are marked, never a reported one. The rule also applies to the keys of the user price file. The CSV export is unchanged, and other analyses that use a price carry no mark.
