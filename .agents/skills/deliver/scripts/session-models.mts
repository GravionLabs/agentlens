// The model and tier of each session of the loop: the flag (or the old `deliver.review.model`), else the
// resolver (resolve-model.mts) with the role of the session and the `Tier:` line of the issue.
import {
  type ConfigLayer,
  type HarnessName,
  RISK_LEVELS,
  type Tier,
  TIERS,
  resolveModel,
} from './resolve-model.mts';

/** `note`: a line for the log. `floor`: why the risk floor applied (`tierFrom` `floor`). */
export type Pick = {
  model: string;
  tier: Tier;
  /** An implementer pick only: the effort of its tier (`models.effort`). */
  effort?: string;
  tierFrom?: 'risk' | 'floor';
  floor?: string;
  note?: string;
};

/** What the review of a role `risk` is picked from. */
export type ReviewChange = {
  /** The highest risk level seen on the pull request. */
  risk?: string;
  /** Why the risk floor applies to the diff (`reviewFloor`), else nothing; without it the floor applies. */
  floor?: () => string | undefined;
};

/** The first `Tier: <tier> — <reason>` line of an issue body; `tier` is unset when it names none of the tiers. */
export function issueTier(body: string): { tier?: Tier; named?: string } {
  const line = /^Tier:[ \t]*([A-Za-z0-9_-]*)/m.exec(body);
  if (!line) return {};
  const named = line[1] as string;
  return { named, tier: TIERS.find((tier) => tier === named.toLowerCase()) };
}

// the same family counts as the same model: `claude-opus-…` and `opus`
const family = (model: string) => /fable|opus|sonnet|haiku/i.exec(model)?.[0].toLowerCase();
const sameModel = (a: string, b: string) =>
  a === b || (family(a) !== undefined && family(a) === family(b));

/** Throws an Error (resolveModel) for a wrong `models` setting, at once and not at the first session. */
export function sessionModels(input: {
  layers: ConfigLayer[];
  harness: HarnessName;
  reviewHarness: HarnessName;
  /** `--model`: wins for every implementer session. */
  model?: string;
  /** `--review-model`, `deliver.review.model`. */
  reviewModel?: string;
}) {
  const { layers, harness, reviewHarness } = input;
  const { warnings } = resolveModel({ role: 'implement', harness, layers });

  function implement(body: string): Pick {
    const { tier, named } = issueTier(body);
    const resolved = resolveModel({ role: 'implement', issueTier: tier, harness, layers });
    // the effort follows the tier, also when a flag names the model
    const run = { tier: resolved.tier, ...(resolved.effort && { effort: resolved.effort }) };
    if (input.model !== undefined) return { model: input.model, ...run };
    const note = tier
      ? undefined
      : `${named === undefined ? 'no Tier: line' : `unknown tier "${named}"`} in the issue: implements with tier ${resolved.tier}`;
    return { model: resolved.model, ...run, note };
  }

  /**
   * The review of an issue, for the loop and the step script alike. A role `risk` takes the tier of the risk level,
   * `strong` where the floor applies, and may run the implementer's model: the fresh session is the independence.
   * A fixed tier or `tier` never runs the implementer's model, as long as a stronger tier has another one.
   */
  function review(body: string, change: ReviewChange = {}): Pick {
    const base = {
      role: 'review',
      issueTier: issueTier(body).tier,
      harness: reviewHarness,
      risk: change.risk,
      layers,
    };
    let resolved = resolveModel(base);
    // a model named by a flag or setting did not come from the risk: no `tierFrom`
    if (input.reviewModel !== undefined) return { model: input.reviewModel, tier: resolved.tier };
    if (resolved.tierFrom) {
      // the floor is only read for a role `risk`; unread is not safe
      const floor = change.floor ? change.floor() : 'the diff was not read';
      if (floor !== undefined) resolved = resolveModel({ ...base, floor: true });
      return {
        model: resolved.model,
        tier: resolved.tier,
        tierFrom: resolved.tierFrom,
        ...(floor !== undefined && { floor }),
      };
    }
    const implementer = implement(body).model;
    for (const tier of TIERS.slice(TIERS.indexOf(resolved.tier) + 1)) {
      if (!sameModel(resolved.model, implementer)) break;
      resolved = resolveModel({ ...base, tier });
    }
    const note = sameModel(resolved.model, implementer)
      ? `review runs the implementer's model (${resolved.model}): no stronger tier than ${resolved.tier} has another one`
      : undefined;
    return { model: resolved.model, tier: resolved.tier, note };
  }

  const retro = resolveModel({ role: 'retro', harness: reviewHarness, layers });
  // the triage of an attention case of an Objective run (deliver-triage) runs on the review harness, as the retro
  const triage = resolveModel({ role: 'triage', harness: reviewHarness, layers });
  /** The review in the start line of the run: the model, or the models by risk. */
  function reviewLine(): string {
    const base = { role: 'review', harness: reviewHarness, layers };
    if (input.reviewModel !== undefined || !resolveModel(base).tierFrom) return review('').model;
    const by = RISK_LEVELS.map((risk) => `${risk} ${resolveModel({ ...base, risk }).model}`);
    return `by risk (${by.join(', ')})`;
  }
  return {
    implement,
    review,
    reviewLine,
    retro: { model: retro.model, tier: retro.tier },
    triage: { model: triage.model, tier: triage.tier },
    warnings,
  };
}
