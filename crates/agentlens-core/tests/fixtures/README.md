# Fixtures

Test data for the adapters, one directory per source (`claude_code/`, `opencode/`, `copilot_cli/`, `vscode_copilot/`, `otel/`), and `poimen/` for the resource samples.

Rules:

- **Synthetic only.** Never commit real sessions: no real prompts, file contents, project paths, user names or secrets. Hand-write the records or scrub a real one completely.
- **No binary blobs.** Build SQLite fixtures in the test from SQL.
- Keep fixtures small; one file per scenario, named after what it shows (`skill_by_slash_command.jsonl`).
- Use `tests/support::TempHome` to lay a fixture out below a temp home directory.

## Retry loops

- `claude_code/retry_loop.jsonl`: one session (`loop-1`) in which `Bash` runs `cargo build --release` three times in a row: the first two calls fail, the third succeeds. Four requests with distinct token counts: the second and the third issued the retries (the first issued the first attempt, the fourth came after the loop). It is part of the output-contract home. Claude Code records no hook runs.
- `copilot_cli/retry_loop.jsonl`: one session (`cp-loop`) in which `bash` runs `npm run lint` three times and fails each time, with a failing `preToolUse` hook run between the first and the second call. The requests come from `session.usage_record` events (no store).

## Context hygiene

- `claude_code/clear_at_start.jsonl`: one session (`clear-1`) opened by a `/clear`, laid out as Claude Code writes it: a `file-history-snapshot` line, the meta caveat message, the `/clear` command message and its empty `local-command-stdout`, then six requests (1,000 to 6,000 tokens) with two compactions. Part of the output-contract home.
- `claude_code/two_compactions.jsonl`: the same six requests and two compactions without a `/clear` (`compact-2`). Part of the output-contract home.
- `claude_code/near_limit.jsonl`: three requests of `claude-test-1` growing from 10,000 to 190,000 tokens (95% of a 200,000 window) without a compaction (`near-1`). Part of the output-contract home, whose user `prices.json` gives the made-up model that window.

## Delegation

- `claude_code/large_context_no_subagents.jsonl`: one session (`deleg-1`, whose id the test sees as the file name) with 20 main-agent requests of `claude-test-1`, each with more than 200,000 tokens of input, and no subagent request. Not part of the output-contract home; the Delegation tests lay it out themselves.

## Cache expiry

- `claude_code/cache_expiry.jsonl`: one session (`cache-1`) of `claude-opus-4-8` with three requests and no 1-hour cache write: the second follows after 2 minutes and reads the cache, the third after a pause of 30 minutes and writes 20,500 tokens again. Part of the output-contract home.
- `claude_code/cache_1h.jsonl`: one session (`cache-1h`) whose first request reports `cache_creation.ephemeral_1h_input_tokens` (18,000 of its 20,000 written tokens); the second request, 30 minutes later, carries no split. Only the adapter test reads it.

## Current client shapes

What the check against real data found that the adapters pass over without a warning (see `docs/guide/sources.md`), hand-written.

- `claude_code/current_client.jsonl` with `claude_code/agent_current.meta.json`: the newer record types, attachments, attribution and usage fields, and meta keys.
- `opencode/current_client.sql`: newer `session` columns, the `session_message` and `event` tables and further part types, added to `session.sql`.
- `copilot_cli/current_client.jsonl`: the `agentId` of the envelope, `parentAgentTaskId` and the totals of `subagent.completed`.
- `vscode_copilot/current_client.json`: further response part kinds, `toolSpecificData` of a terminal call and `result.metadata`.

## Resource samples

- `poimen/resources.jsonl`: three lines in the format of poimen's samples file, of two sessions (`sess-a` of Claude Code with PSS, `sess-b` of Copilot CLI with RSS); one process carries a command line with arguments.
- `poimen/broken.jsonl`: two readable lines around a line that is no JSON and a line of an unknown version, followed by an unfinished line.
