// The state of the run of one repository (run-repository.mts): what it was given, what it has done with each issue,
// and the small acts every part of the run shares (the limits gate, the stage label, a note on the issue, the events).
import path from 'node:path';
import type { Origin } from './event-dir.mts';
import { type Emit, reasonCode } from './events.mts';
import type { RepositoryContext, RepositoryOptions } from './repository-types.mts';
import { type LimitKind, type RunEvent, limits, readRunEvents } from './gates/limits.mts';
import { setStageGate } from './gates/stage.mts';
import { type Note, handoverNote } from './handover.mts';
import { MergeLocks, Slots } from './parallel.mts';
import { type BlockedReason, finishReport } from './program-status.mts';
import {
  type Output,
  PHASES,
  type Phase,
  firstLine,
  sleep,
  titleOf,
} from './repository-common.mts';
import type { Tier } from './resolve-model.mts';
import { judgeRisk } from './review.mts';
import type { Pick } from './session-models.mts';
import { type StageEvent, stageAfter } from './stage.mts';
import type { StopSignal } from './stop-signal.mts';
import type { Item, Pull, Tracker } from './tracker.mts';

/** The fields of `deliver.merged`, under `deliver` as the profile rule wants them. */
type MergedFields = { repo: string; issue: number; pr?: string; risk?: string };
/** The `deliver` object of the body of a `deliver.merged` event. */
const mergedFields = (body: Record<string, unknown> | undefined): MergedFields =>
  body?.deliver as MergedFields;

export class RepositoryRun {
  readonly context: RepositoryContext;
  readonly options: RepositoryOptions;
  readonly root: string;
  readonly tracker: Tracker;
  readonly runDir: string;
  readonly signal: StopSignal;
  readonly say: Output['say'];
  readonly log: Output['log'];
  readonly slots: Slots;
  readonly mergeLock: ReturnType<MergeLocks['of']>;
  /** What a run starts with: an issue of tier standard; the tier of each issue decides its own sessions. */
  readonly standard: {
    implement: ReturnType<RepositoryOptions['models']['implement']>;
    review: ReturnType<RepositoryOptions['models']['review']>;
  };
  readonly modelLine: string;
  /** The events; nothing is written before `openEvents`. */
  emit: Emit = () => {};
  /** The run of the events (a UUIDv7) and their directory, once open. */
  eventRun = '';
  eventDir: string | undefined;
  // the events this run emitted: the limits gate reads them besides the run file, which may be missing (no events
  // directory) or miss a line (a failed write never stops a delivery)
  private readonly journal: RunEvent[] = [];
  private reportedSessions = 0;
  /** Whether OSC 7501 shows the run blocked: it stays until the next task starts. */
  blockedShown = false;
  readonly statusTitle: string;
  /** The risk level each pull request stated when it was last read, by issue: for the report and the notes. */
  readonly risks = new Map<number, string>();
  // a note about the model of an issue is logged once per run
  private readonly modelNotes = new Set<string>();
  private harnessFailures = 0;
  harnessDead: { count: number; exit: number | null } | undefined;
  private readonly harnessWaits: readonly number[];
  /** The items whose conflict got its repair session: one per item and run. */
  readonly repairTried = new Set<number>();
  readonly aside = new Map<number, string>();
  // handed over by rule (the guard): a person merges the pull request, it is no failure
  readonly handedOver = new Map<number, string>();
  readonly handedPulls = new Map<number, { item: Item; pull: Pull }>();
  // the issues this run started a session for: its worktrees are swept at the end
  readonly worked = new Set<number>();
  // handed-over pull requests a person merged during the wait: nothing is left to look at
  readonly mergedByPerson = new Set<number>();
  readonly merged: string[] = [];
  /** The minutes per phase of the issues that ended in this run. */
  readonly phaseTotals = Object.fromEntries(PHASES.map((phase) => [phase, 0])) as Record<
    Phase,
    number
  >;
  waiting: string[] = [];
  total = 0;
  /** What the triage applied, the items it took out of the run, and its prepared texts for "needs you". */
  readonly triaged: string[] = [];
  readonly dropped = new Set<number>();
  readonly triageNeeds: string[] = [];
  /** The repairs of a red base in this run, the Bug of the last one, and why the run must end. */
  repairs = 0;
  repairBug: Item | undefined;
  baseBlocked = '';
  /** What needs a person at the end of the run; OSC 7501 of `run.finished` counts it. */
  needsYou: string[] = [];

  /** `harnessWaits`: the waits after a harness failure in a row, in minutes; one more failure ends the run. */
  constructor(context: RepositoryContext, harnessWaits: readonly number[]) {
    this.context = context;
    this.options = context.options;
    ({
      root: this.root,
      tracker: this.tracker,
      runDir: this.runDir,
      signal: this.signal,
    } = context);
    ({ say: this.say, log: this.log } = context.out);
    this.harnessWaits = harnessWaits;
    const { models, retro, parallel, base } = this.options;
    this.standard = { implement: models.implement(''), review: models.review('') };
    this.modelLine = `implement by the issue's tier (standard ${this.standard.implement.model}), review ${models.reviewLine()}, retro ${retro.enabled ? retro.model : 'off'}`;
    // every role session (implementer, review, repair, retro) takes a slot; the events report the running ones
    const onSessions = (running: number) => this.onSessions(running);
    // an Objective run shares its slots across the repositories: this one holds at most `parallel` of them
    this.slots = context.slots
      ? context.slots.within(parallel, onSessions)
      : new Slots(parallel, onSessions);
    this.mergeLock = (context.mergeLocks ?? new MergeLocks()).of(this.tracker.repo, base);
    this.statusTitle = titleOf(this.options);
  }

  private onSessions(running: number): void {
    if (running === this.reportedSessions) return;
    this.reportedSessions = running;
    const { repo } = this.tracker;
    this.emit('deliver.sessions', { deliver: { repo, running, limit: this.slots.limit } });
  }

  /** Opens the events: from now on every event goes to the sink, the journal and OSC 7501. */
  openEvents(): { run: string; dir: string | undefined; origin: Origin } {
    const opened = this.context.events.open();
    this.eventRun = opened.run;
    this.eventDir = opened.dir;
    this.emit = (type, body, tone) => {
      this.context.events.emit(type, body, tone);
      this.journal.push({ ...body, type });
      this.status(type, body);
    };
    return opened;
  }

  private sessionsLine = () => `${this.slots.active} of ${this.slots.limit} sessions running`;

  /** OSC 7501 to the controlling terminal (ADR 0007): the events stay the source for displays. */
  private status(type: string, body: Record<string, unknown> | undefined): void {
    const report = this.context.status;
    const title = this.statusTitle;
    if (type === 'run.started') {
      report({ state: 'working', title });
    } else if (type === 'attention' && body?.needsYou) {
      this.blocked(this.blockedReason(String(body.id)), String(body.text ?? ''));
    } else if (type === 'deliver.merged' && mergedFields(body).risk === 'high') {
      const { issue, pr } = mergedFields(body);
      this.blocked('risk-high', `#${issue} merged at risk high: ${String(pr)}`);
    } else if (type === 'task.started' && this.blockedShown) {
      this.blockedShown = false;
      report({ state: 'working', title, msg: this.sessionsLine() });
    } else if (type === 'deliver.sessions' && !this.blockedShown) {
      // the number of running sessions; a blocked report stays until the next task starts
      report({ state: 'working', title, msg: this.sessionsLine() });
    } else if (type === 'run.finished') {
      report(finishReport(body, title, this.needsYou.length));
    }
  }

  /** OSC 7501 `blocked`: it stays until the next task starts. */
  blocked(reason: BlockedReason | undefined, msg: string): void {
    this.blockedShown = true;
    this.context.status({
      state: 'blocked',
      kind: 'question',
      reason,
      title: this.statusTitle,
      msg,
    });
  }

  /** Why an attention blocks the run, as far as OSC 7501 names it. */
  blockedReason(attention: string): BlockedReason | undefined {
    if (attention === 'handover-wait') return 'handover';
    if (attention === 'blockers-wait') return undefined;
    const nr = Number(/^aside-(\d+)$/.exec(attention)?.[1]);
    if (this.handedOver.has(nr)) return 'handover';
    return this.aside.get(nr)?.startsWith('needs-decision') ? 'decision' : undefined;
  }

  /** The limits gate (gates/limits.mts) over the events of this run: whether one more counted session may start. */
  allowed(item: Item, kind: LimitKind, step?: string) {
    const gate = (events: RunEvent[]) =>
      limits({ events, issue: item.id, kind, repo: this.tracker.repo, step });
    const own = gate(this.journal);
    const written = this.eventDir && readRunEvents(this.eventDir, this.eventRun);
    // the stricter one: a count that misses an event never allows an extra session
    return !written || own.result !== 'pass' ? own : gate(written);
  }

  /** The event of a counted session, written before the session starts: the limits gate counts it. */
  counted(item: Item, kind: LimitKind, name: string, text: string, n?: number): void {
    this.emit('step.started', {
      task: `issue-${item.id}`,
      step: { name, ...(n !== undefined && { n }), text },
      deliver: { counted: kind },
    });
  }

  /** Writes the stage of the issue after the event. A failing call is logged: the label never decides about the run. */
  mark(item: Item, event: StageEvent): void {
    const { result, reason } = setStageGate(this.tracker, item, stageAfter(event));
    if (result !== 'pass') this.log(`#${item.id} stage label not written: ${reason}`, 'warn');
  }

  /** Comments on the issue, once per marker. A failing call is logged, as for the label. */
  note(item: Item, { marker, body }: Note): void {
    try {
      this.tracker.commentOnce(item, marker, body);
    } catch (error) {
      this.log(`#${item.id} issue comment not written: ${firstLine(error)}`, 'warn');
    }
  }

  /** Tells the person on the issue why it is theirs now, once per reason and head of the pull request. */
  tell(item: Item, pull: Pull | undefined, reason: string, planned: boolean): void {
    let head = 'none';
    if (pull) {
      try {
        head = this.tracker.compareRefs(pull).head;
      } catch {
        head = 'unknown';
      }
    }
    const urls = pull ? [pull.url, ...(pull.others ?? [])] : [];
    const risk = this.risks.get(item.id);
    this.note(item, handoverNote({ reason, planned, head, urls, risk }));
  }

  /** Reads the level from `## Risk` of the pull request, at least the expected level of the issue; a failed read is no level. */
  readRisk(id: number, pull: Pull, issueBody: string): string | undefined {
    let level: string | undefined;
    try {
      level = judgeRisk(this.tracker.pullBody(pull), issueBody).level;
    } catch (error) {
      this.log(`#${id} risk level unreadable: ${firstLine(error)}`, 'warn');
    }
    if (level) this.risks.set(id, level);
    else this.risks.delete(id);
    return level;
  }

  picked(
    item: Item,
    { model, tier, tierFrom, effort, note }: Pick,
  ): { model: string; tier: Tier; tierFrom?: Pick['tierFrom']; effort?: string } {
    const line = note && `#${item.id} ${note}`;
    if (line && !this.modelNotes.has(line)) {
      this.modelNotes.add(line);
      this.log(line, 'warn');
    }
    return { model, tier, ...(tierFrom && { tierFrom }), ...(effort && { effort }) };
  }

  /** The events an orchestrator reacts to (contract: references/loop.md of `deliver`). */
  emitMerged(issue: number, pr: string | undefined): void {
    const deliver: MergedFields = {
      repo: this.tracker.repo,
      issue,
      pr,
      risk: this.risks.get(issue),
    };
    this.emit('deliver.merged', { deliver }, 'success');
  }

  emitSetAside(type: 'handover' | 'aside', issue: number, pr: string | undefined, why: string) {
    const reason = reasonCode(why);
    this.emit(
      `deliver.${type}`,
      {
        reason,
        // a line of an event is limited, and findings can be long
        text: why.slice(0, 1000),
        deliver: {
          repo: this.tracker.repo,
          issue,
          pr,
          ...(reason === 'deliver.needs-decision' && { hold: 'needs-decision' }),
        },
      },
      'warning',
    );
  }

  /** A session ran fine: the harness failures in a row start again from none. */
  harnessWorked(): void {
    this.harnessFailures = 0;
  }

  /**
   * A harness failure (exit ≠ 0, no pull request, no timeout kill): waits `harnessWaits` in turn, `then` goes on. Past
   * them the harness is dead and the run ends: true, without a wait.
   */
  async harnessFailed(id: number, exit: number | null, then: string): Promise<boolean> {
    this.harnessFailures += 1;
    if (this.harnessFailures > this.harnessWaits.length) {
      this.harnessDead = { count: this.harnessFailures, exit };
      return true;
    }
    const minutes = this.harnessWaits[this.harnessFailures - 1]!;
    this.log(
      `#${id} harness failed (exit ${exit}, ${this.harnessFailures} in a row): waits ${minutes} min, ${then}`,
      'warn',
    );
    for (let half = 0; half < minutes * 2 && !this.signal.stopped; half++) await sleep(30);
    return false;
  }

  /** The environment of the session token for the calls that change something. A failed mint throws. */
  async actEnv(): Promise<Record<string, string>> {
    const { source, fixed } = this.context.token;
    const token = source ? (await source.current()).token : fixed;
    return token ? this.tracker.sessionEnv(token) : {};
  }

  /** The environment of a session: its token (an app token is renewed when less than the session timeout is left). */
  async sessionEnv(): Promise<NodeJS.ProcessEnv> {
    const { source, fixed } = this.context.token;
    // the merge keeps the login of the user
    const sessionToken = source ? await source.current() : undefined;
    if (sessionToken?.renewed) this.log('app token minted for this session', 'dim');
    const token = sessionToken?.token ?? fixed;
    const env: NodeJS.ProcessEnv = {
      // -p stops subagents 10 minutes after the last turn unless the ceiling is off
      CLAUDE_CODE_PRINT_BG_WAIT_CEILING_MS: '0',
      ...process.env,
      DELIVER_RUN: this.context.runId,
      ...(token ? this.tracker.sessionEnv(token) : {}),
    };
    // the session gets the token, never the way to mint one
    for (const name of [
      'DELIVER_SESSION_TOKEN',
      'DELIVER_APP_ID',
      'DELIVER_APP_KEY_FILE',
      'DELIVER_APP_KEY_COMMAND',
      'DELIVER_APP_API_URL',
      // a session gets only the file it writes
      'DELIVER_REVIEW_FILE',
      'DELIVER_RETRO_FILE',
      'DELIVER_TRIAGE_FILE',
    ])
      delete env[name];
    return env;
  }

  /** The worktree of an issue (or of the retro, a triage case) beside the checkout. */
  worktree(name: string | number): string {
    return path.join(path.dirname(this.root), `${path.basename(this.root)}-wt-${name}`);
  }

  /** Whether `#<id>` is merged in this run. */
  isMerged(id: number): boolean {
    return this.merged.some((line) => line.startsWith(`#${id} `));
  }

  /** The progress of the run: the issues merged of all it knows. */
  progress(): void {
    this.emit('progress', { done: this.merged.length, total: this.total, label: 'PBIs' });
  }
}
