# The current session

`agentlens status` prints one short line about the session you are working in, made for a status line or a shell prompt:

```console
$ agentlens status
~$1.24 · 1.55 M tokens · context 84.21 k (42%)
```

Agents get the same data from the [MCP](mcp-server.md) tool `status`, so you can ask one what its session costs.

To watch every session that is active now instead of one, open the [Live view](application.md#live) of the desktop application: it lists them with these figures and updates itself while it is open.

## What the line counts

- **Cost** of the whole session with its subagents, in USD: what the client reported plus what AgentLens computed from the tokens and a price table. A `~` says that the figure is not all reported by the client: a part is estimated, or some requests have no price and are missing from it. `n/a` says that no request has a price; the cost is unknown, not zero. See [Measured and estimated](measured-and-estimated.md).
- **Tokens** of the whole session with its subagents, all classes together (input, output, cache read and cache write), rounded.
- **Context**: what the main agent sent with its latest request, and its share of the context window of the model. The share is left out when the window is unknown; `n/a` says that there is no size, for example right after a compaction.

## Which session it is

With `--session <ID>` it is that session, whatever its directory or age. An id that several sources have is an error that names them; `--source` chooses one.

Without it, it is the most recently active session of the current directory, or of `--project <DIR>`, with activity in the last 24 hours; `--since` sets another start. A session belongs to the directory when it ran in it or in a directory above it, up to the root of the git working tree. A linked worktree is a working tree of its own: it does not show the sessions of the main repository, and the other way round. Outside a git repository only the directory itself counts.

**Pass the id when several sessions run in one directory**, else the line can be about another one than yours.

Without a session the command prints nothing and ends with status 0, because a status line runs before the first record of a session exists. `--until` is ignored.

## JSON

`--format json` prints the session as one object with its id, source, project, worktree, branch, model, times, requests, the four token classes, `measured_usd`, `estimated_usd`, `unpriced_requests`, the context size, window and share, and the running subagents; `null` without a session. There is no CSV. Warnings about reading the session files go to stderr, so stdout has at most one line without `--format json`.

## Status line of Claude Code

Claude Code runs a command for its [status line](https://code.claude.com/docs/en/statusline) and passes the session as JSON on stdin, with the id in `session_id`. Save this as `~/.claude/statusline.sh` and make it executable; it needs [`jq`](https://jqlang.org/):

```sh
#!/bin/sh
session=$(jq -r '.session_id')
exec agentlens status --source claude-code --session "$session" 2>/dev/null
```

Then add it to `~/.claude/settings.json`:

```json
{
  "statusLine": {
    "type": "command",
    "command": "~/.claude/statusline.sh"
  }
}
```

AgentLens does not install this for you.

## Shell prompt

The line of the current directory in the prompt of zsh, on the right (`%1v` shows the text as it is, with its `$` and `%`):

```sh
autoload -Uz add-zsh-hook
agentlens_status() { psvar[1]=$(agentlens status 2>/dev/null) }
add-zsh-hook precmd agentlens_status
RPROMPT='%1v'
```

Or of bash, on a line above the prompt:

```sh
PS1='$(agentlens status 2>/dev/null)\n\w\$ '
```

The command reads the session files each time the prompt is shown.
