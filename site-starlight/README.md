# Spike: the docs on Astro Starlight (not merged)

Throwaway build of `docs/` with Astro 7.5.1 and Starlight 0.43.3 and a theme draft that looks like the
VitePress default theme. Report: GravionLabs/skills `docs/spikes/starlight-vitepress-theme.md` (#1676).

```powershell
cd site-starlight
npm ci
npx astro build      # dist/
npx astro preview    # http://localhost:4321
```

`docs/spike-theme-sample.md` is a page of this spike only (callouts, code, Mermaid, table).
