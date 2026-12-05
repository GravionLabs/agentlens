// The output of a session of the loop (run-repository.mts): the stream-json of Claude Code or the plain lines of
// another harness, shown in the log, and what the loop keeps of it.
import type { Output, Session } from './repository-common.mts';

/** One line of the stream-json of Claude Code, as far as the loop reads it. */
type StreamRecord = {
  type?: string;
  num_turns?: number;
  total_cost_usd?: number;
  is_error?: boolean;
  result?: string;
  parent_tool_use_id?: string | null;
  message?: {
    usage?: Record<string, number | undefined>;
    content?: { type: string; text?: string; name?: string; input?: Record<string, unknown> }[];
  };
};

export const noteBlocked = (text: string, session: Session): void => {
  const blocked = /^result:\s*blocked\s+(.+)$/.exec(text.trim());
  if (blocked) session.blocked = blocked[1]?.slice(0, 300);
};

/** True for the final `result` record of a session whose text ends with a `result:` line. */
export function finishedResult(line: string): boolean {
  if (!line.startsWith('{')) return false;
  try {
    const event: StreamRecord = JSON.parse(line);
    if (event?.type !== 'result' || event.is_error || typeof event.result !== 'string')
      return false;
    const last = event.result.trimEnd().split('\n').pop() ?? '';
    return /^result: (pr \S+|needs-decision|reviewed (approve|changes)|retro \S+|blocked\b.*)$/.test(
      last.trim(),
    );
  } catch {
    return false;
  }
}

/** A plain line of the harness, without color codes; empty for an empty line. */
export const plainLine = (line: string): string =>
  line.replace(/\u001b\[[0-9;]*[A-Za-z]/g, '').trimEnd();

/** Prints the readable part of one stream record and keeps the numbers of the session. */
export function render(say: Output['say'], line: string, session: Session): void {
  let event: StreamRecord;
  try {
    event = JSON.parse(line);
  } catch {
    noteBlocked(line, session);
    say(`  ${line}`);
    return;
  }
  if (!event || typeof event !== 'object') return;
  if (event.type === 'result') {
    session.turns = event.num_turns ?? 0;
    session.costUsd = event.total_cost_usd ?? 0;
  }
  if (event.type !== 'assistant') return;
  const main = !event.parent_tool_use_id;
  const usage = event.message?.usage;
  if (main && usage) {
    const context =
      (usage.input_tokens ?? 0) +
      (usage.cache_read_input_tokens ?? 0) +
      (usage.cache_creation_input_tokens ?? 0);
    session.peakContext = Math.max(session.peakContext, context);
  }
  for (const block of event.message?.content ?? []) {
    if (block.type === 'text' && main) {
      for (const text of String(block.text).split('\n')) {
        if (!text.trim()) continue;
        noteBlocked(text, session);
        say(
          `  ${text.trim().slice(0, 160)}`,
          text.trim().startsWith('result:') ? 'info' : undefined,
        );
      }
    }
    if (block.type === 'tool_use') {
      const input = block.input ?? {};
      const what = String(input.description ?? input.file_path ?? input.command ?? '');
      say(`  ${main ? '' : '  '}· ${block.name} ${what.split('\n')[0].slice(0, 100)}`, 'dim');
    }
  }
}
