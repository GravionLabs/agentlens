# Release mode

Release heads (`release/next`, `release/<x.y>`) into the default branch have no issue number. The caller supplies `title`; step 1 skips `gh issue view`.

Body (step 3):

```markdown
## Summary

Release of `<branch>` into `<base>`.

<risks_above_plan>

## Merged pull requests

- #<n> <title>

## Release review notes

- <one bullet per line of `release_review_notes`>

## Verification

<as in step 3, one sentence>

Closes #<feature_number>
```

- `<risks_above_plan>` is the caller's `risks_above_plan` section (`## Risks above plan`, one line per merged `risk-raised` pull request with both levels, or `None.`), placed before the changelog and the merged list; without the input write `## Risks above plan` and `None.`.
- `## Release review notes` only when `release_review_notes` is non-empty, else the section is left out.
- `Closes #<feature_number>` only when `feature_number` is passed, else none. Never `Closes #<issue_number>`.
- Reviewer (step 5) unchanged. `auto_merge` is forced false (step 6 never runs).
- Output (step 7): PR number, URL, footer `none` in release mode without `feature_number`.
