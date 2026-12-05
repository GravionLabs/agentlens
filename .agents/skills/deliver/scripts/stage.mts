// The stage label of an issue (ADR 0017): `agent:handover`, the one `agent:*` label an executor writes, when it hands
// the issue to a person. Every other `agent:*` label is removed when the work on the issue goes on or is merged.
// A label is a hint, never an authorization: a person can set it.

export const STAGES = ['handover'] as const;
export type Stage = (typeof STAGES)[number];

export const LABEL_PREFIX = 'agent:';
export const labelOf = (stage: Stage): string => `${LABEL_PREFIX}${stage}`;

export const STAGE_LABELS: Record<Stage, { color: string; description: string }> = {
  handover: { color: '5319e7', description: 'deliver: handed to a person' },
};

export type StageEvent = 'goes-on' | 'set-aside' | 'handed-over' | 'merged';

const AFTER: Record<StageEvent, Stage | undefined> = {
  'goes-on': undefined,
  'set-aside': 'handover',
  'handed-over': 'handover',
  merged: undefined,
};

/** The stage of an issue after the event; `undefined`: no `agent:*` label is left. */
export const stageAfter = (event: StageEvent): Stage | undefined => AFTER[event];

/** The stage the labels name; another `agent:*` label names none. */
export const stageOf = (labels: string[]): Stage | undefined => {
  const names = labels.map((name) => name.toLowerCase());
  return STAGES.find((stage) => names.includes(labelOf(stage)));
};

// The readiness labels of an issue (#1369): set by people and by `planner refine`, read by `next-issue` and the loop.
// `sync-labels` creates the missing ones with this color and description; an existing label is left unchanged.
export const READINESS_LABELS: Record<string, { color: string; description: string }> = {
  ready: {
    color: '0e8a16',
    description: 'Accepted for unattended work; valid for the recorded text',
  },
  'needs-refinement': {
    color: 'fbca04',
    description: 'Not ready: planner refine checks the issue',
  },
  'needs-decision': {
    color: 'd93f0b',
    description: 'Open decision: a person answers the question first',
  },
  interactive: { color: '1d76db', description: 'A person does this work, not the unattended loop' },
};
