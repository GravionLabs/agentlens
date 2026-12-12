# Theme sample

A page of the spike (GravionLabs/skills#1676) with every element the docs do not use yet, to compare the
two themes. It is not merged.

## Callouts

> [!NOTE]
> A note: `inline code` and a [link](guide/getting-started.md).

> [!TIP]
> A tip.

> [!WARNING]
> A warning.

> [!CAUTION]
> A danger block.

## Code

```ts
export function sum(a: number, b: number): number {
  return a + b; // a comment
}
```

## Diagram

```mermaid
flowchart LR
  Sessions --> AgentLens --> Report
```

## Table

| Client      | Measured | Estimated |
| ----------- | -------- | --------- |
| Claude Code | yes      | no        |
| OpenCode    | partly   | yes       |
