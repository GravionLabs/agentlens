# Changelog

All notable changes to GravionLabs/agentlens are documented here.
Versioning follows [Semantic Versioning](https://semver.org/).

---

## [0.21.0] — 2026-12-25

### Documentation
- ADR on the source of resource data (#707)
- Build`.
- Build` too (the change touches `docs/guide/sources.md`) |
- **ui**: Page header and card come from helix-ui, the frame from /workbench (#711)


### Features
- **adapters**: Read poimen resource samples as normalized values (#709)
- **analyzers**: Resources analysis with peak memory, CPU time and the top commands (#710)
- **cli**: Agentlens resources and the MCP tool resources (#712)
- **app**: Resources view (#713)


### Refactoring
- **ui**: Page header and card come from helix-ui, the frame from /workbench (#711)


## [0.20.2] — 2026-12-24

### Refactoring
- **test**: One integration test binary per crate


## [0.20.1] — 2026-12-20

### Documentation
- **ci**: App.yml names the rulesets that require the app check


## [0.20.0] — 2026-12-20

### Features
- **demo**: Demo backend so the app runs in a browser without Tauri (#688) (#694)
- **site**: Generated screenshots in light and dark (`pnpm screenshots`) (#689) (#696)


## [0.19.4] — 2026-12-19

### Bug Fixes
- License agentlens under MIT OR Apache-2.0 (#691)


## [0.19.0] — 2026-12-14

### Documentation
- Assemble`: built, links valid, app under `app/`.


### Features
- **site**: Build the docs site with Astro Starlight and helix-starlight (#670) (#676)


## [0.18.0] — 2026-12-13

### Documentation
- ADR for the Raycast extension: place, data access, tooling next to Angular (#405) (#653)
- Client formats checked against real data, with a last-checked note per source (#418) (#657)
- **agents**: Name the helix version rule and the settings registry (#667)


### Features
- **cli**: Opt-in JSON envelope with schema_version (#599) (#655)
- **theme**: Light/Dark/System through HxTheme.mode instead of HelixDark (#581) (#661)
- **settings**: Settings route with hx-settings-view and the shared helix groups (#582) (#662)
- **settings**: Settings route with hx-settings-view and the shared helix groups (#582) (#665)
- **settings**: Interface size and token format as settings items (#583) (#666)


### Refactoring
- **app**: The window frame is HxAppShell instead of helix-shell (#651) (#659)
- **updater**: Updates through helix-tauri and tauri-plugin-helix (#652) (#660)


### Reverts
- **theme**: Light/Dark/System through HxTheme.mode instead of HelixDark (#581) (#661)


## [0.17.0] — 2026-12-05

### Bug Fixes
- **analyzers**: Detail nodes in the call tree: skill loads, compactions, tool-call groups (#603) (#647)


### Features
- **analyzers**: An AgentCall marker on the timeline (#389) (#642)
- **analyzers**: Flow --section calls --session: call tree of agent runs and forked skills (#388) (#643)
- **core**: Events name the agent run they belong to (#602) (#645)
- **analyzers**: Flow --section calls: aggregated call graph over a period (#601) (#646)
- **analyzers**: Detail nodes in the call tree: skill loads, compactions, tool-call groups (#603) (#647)


### Security
- Renovate opens one grouped pull request on release/next (#640)
- Renovate opens one grouped pull request on release/next (#640)
- Renovate opens one grouped pull request on release/next (#640)
- Renovate opens one grouped pull request on release/next (#640)


## [0.16.1] — 2026-12-05

### Bug Fixes
- **ci**: Issues runs on pull_request instead of pull_request_target (#638) (#639)
- **deps**: Match the npm Tauri packages to the locked crates (#635)


## [0.16.0] — 2026-12-04

### Bug Fixes
- **deps**: Fix the Dependabot alerts and update Rust to 1.100 (#613) (#614)
- **test**: Compare the tips skill file by path components (#577) (#615)
- **adapters**: Copilot CLI sessions show no cost although the session store records AI credits (#499) (#618)
- **app**: The filter bar in the topbar looks cramped and clipped (#617) (#625)


### Documentation
- **analyzers**: A NoOutcome finding (#607) (#624)
- **app**: An application icon that stays legible at small sizes (#629) (#630)


### Features
- Sessions carry their commits and pull requests (#501) (#619)
- The files touched per session as a scope signal (#503) (#620)
- ContextHygiene also lists strong context growth without a compaction (#504) (#622)
- A StuckSession finding (#502) (#621)
- **analyzers**: Cost per commit and per pull request in cost (#606) (#623)
- **analyzers**: A NoOutcome finding (#607) (#624)
- **analyzers**: ModelMix for models without a list price from measured AI credits (#605) (#626)
- **app**: An application icon that stays legible at small sizes (#629) (#630)


### Reverts
- **deps**: Fix the Dependabot alerts and update Rust to 1.100 (#613) (#614)
- A StuckSession finding (#502) (#621)


## [0.15.1] — 2026-12-03

### Bug Fixes
- **deps**: 7-day minimum release age (#532)
- **deps**: Renovate opens its pull requests against the default branch (#532)
- **site**: Remove the temp directories of the assemble test (#591)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **ci**: Pass the CI app secrets to the release branch workflow (#532) (#594)


### Documentation
- Renovate targets the default branch (#532)


### Security
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)
- **deps**: 7-day minimum release age and actions pinned to commit SHAs (#532) (#533)


## [0.15.0] — 2026-11-27

### Bug Fixes
- A CacheExpiry advice finding (#448) (#509)
- Keep eslint off the vendored skills (#513)
- **test**: Give the unused call of a skill-files test a fixed time window (#529) (#530)
- **release**: Grant id-token and attestations permissions to tauri-app.yml (#527) (#528)
- The frontend sample test fails once the fixtures age out of the unused window (#540) (#541)
- **ui**: Rubric audit of the cost What if form (#556) (#572)
- **ui**: Retry button in the error state of the analysis views (#571) (#574)
- **ci**: Follow the major tag @v1 instead of @main (#534)


### Documentation
- Project style guide on the Helix base guide, linked from AGENTS.md (#555) (#569)


### Features
- Quality signals per skill in the skill report (#446) (#508)
- A CacheExpiry advice finding (#448) (#509)
- Agentlens tips in the CLI and the MCP server (#449) (#510)
- Did a tip pay off — a finding before and after a date (#451) (#512)
- Tips in the application (#450) (#514)
- A SkillQuality advice finding (#447) (#515)


### Refactoring
- **styles**: Move the stylesheets from SCSS to CSS (#535) (#536)
- **ui**: Selects and filter checkboxes on hx-select and hx-switch in an hx-field (#552) (#566)
- **ui**: Toggles, tabs and row actions on hx-select-button, Helix tabs and hx-button (#553) (#567)
- **cost**: The What if form as the Helix reference form (#554) (#568)
- **styles**: No control look in styles.scss, font sizes on the type scale, no literal colors (#557) (#570)


### Reverts
- Project style guide on the Helix base guide, linked from AGENTS.md (#555) (#569)


## [0.14.0] — 2026-10-31

### Bug Fixes
- **advice**: Name Context size rows by project and session id, head the column Session (#491)
- Count an MCP server installed twice once per request
- Count each request once when several agent entries match


### Features
- Cost --without estimates the tokens and cost saved by removing an item (#342) (#492)
- Cost --without estimates the tokens and cost saved by removing an item (#342)
- A ModelMix finding, with the model on every timeline point (#345) (#493)
- **core**: A ModelMix advice finding and the model on timeline points (#345)
- **app**: Model mix finding, model in the timeline tooltip and switch marker (#345)
- A ContextHygiene finding, with a count of /clear per session (#346) (#494)
- **core**: A ContextHygiene advice finding and EventKind::Clear (#346)
- **app**: Context hygiene finding in types, advice view, glossary and docs (#346)
- A Delegation finding (#347) (#495)
- **core**: A Delegation advice finding (#347)
- **app**: Delegation finding in types, advice view, glossary and docs (#347)
- What-if removal in the application and the MCP server (#343) (#496)


## [0.13.0] — 2026-10-30

### Features
- **app**: Role filter in the filter bar (#466) (#486)
- **app**: Vs. previous period deltas in the overview, skills, cost and efficiency views (#341) (#487)
- A RetryLoops finding (#344) (#488)
- **core**: A RetryLoops advice finding (#344)
- **app**: Retry loops finding in types, glossary and docs (#344)


## [0.12.0] — 2026-10-30

### Bug Fixes
- **advice**: Fail soft on the price file and price unpriced context at the average (#445)
- **adapters**: One summary warning for Claude Code subagents without a meta file (#468) (#471)
- **adapters**: One summary warning for Claude Code subagents without a meta file (#468)
- **adapters**: Summarize missing subagent meta files once per scan (#468)
- **analyzers**: Efficiency roles per --section, runs without requests, order-independent run info (#402)
- Allow many arguments in the two run functions that got --role (#415)
- Windows: Installation ändert PATH bzw. PATH ist nach der Installation ungültig (#443) (#481)
- NSIS hook leaves an unreadable user PATH untouched and backs up the old value (#457)
- **app**: Windows setup leaves PATH alone, uninstall removes the entry (#463) (#484)


### Documentation
- Restore PATH on Windows from the backup (#459)
- **adr**: ADR 0008 puts the CLI on the Windows PATH from the application (#482)


### Features
- Impact per advice finding, findings ranked by it (#445) (#452)
- **advice**: Rank the findings by what they could save (#445)
- **app**: Show rank and saving per advice finding (#445)
- **core**: Resolve git worktree paths to their main repository (#423) (#453)
- --session filter for one session in the CLI and the MCP server (#437) (#454)
- --session filter for one session in the CLI and the MCP server (#437)
- **analyzers**: Cost --by session with peak context and subagent share (#400) (#455)
- Issue number from commit messages when the branch has none (#401) (#464)
- **core**: Agent runs with parent, caller and depth in the model (#387) (#467)
- **adapters**: Agent runs for Copilot CLI, OpenCode and OTel (#465) (#469)
- **analyzers**: Efficiency --section roles: cost, requests and cache per agent type (#402) (#473)
- **analyzers**: Efficiency roles table per skill, workflow phase and agent type (#402)
- --role filter on cost, efficiency, flow and compare (#415) (#475)
- --role filter for cost, efficiency, flow and compare (#415)
- **app**: Custom period with last N hours or days and a date range (#337) (#477)
- **analyzers**: Trend analysis of the period against the previous one (#339) (#478)
- **cli**: Trend command and MCP tool (#340) (#479)
- **core**: Install and remove command line tools edit the Windows user PATH (#462) (#483)


## [0.11.2] — 2026-10-29

### Documentation
- Integrate on release/next and run CI on pull requests into it (#425)
- Roadmap for 0.12 to 1.0 after the move to apm-hub 3 (#438)
- Roadmap for 0.12 to 1.0 after the move to apm-hub 3
- Keep 0.12 small, periods and trends move to 0.13


## [0.11.0] — 2026-10-28

### Bug Fixes
- Show a sample data label, guard the period and cover the helix views (#349)
- Address review of until filter (#336)
- Keep n/a last in both directions in the flow tables (#351)
- Match column filters against the text shown (#351)
- Show Refreshing while an analysis loads instead of a dead Refresh (#351)
- Drop the source column filters, the filter bar filters by source (#351)
- Hide the custom window preview in the filter bar (#428) (#429)


### Documentation
- Add ADR 0007 on helix-ui and chart.js (#348)
- Address review of ADR 0007 (#348)
- List the remaining hand-written components in ADR 0007 (#351)
- Describe the new toolbar, tables and Refresh placement (#351)
- Bring AGENTS.md, ADR 0007 and the chart spike to the state after #351 (#351)


### Features
- Add until to the session filter (#336)
- Expose --until in the CLI and MCP server (#336)
- Migrate the views to helix-ui (#351) (#382)


## [0.10.5] — 2026-10-14

### Bug Fixes
- Recover poisoned locks instead of panicking, and complete the glossary and status bar docs (#352)


## [0.10.3] — 2026-10-13

### Bug Fixes
- Build PATH with the platform separator in the cli_tools tests


## [0.10.2] — 2026-10-13

### Bug Fixes
- Tell a failed update installation from a failed check (#300) (#308)
- Tell a failed update installation from a failed check (#300)
- Harden the update failure states (#300)
- Address review findings for rounded token counts (#301)
- Address review findings for installer sidecars (#304)
- NSIS PATH hook skips near-limit values and works in every install mode (#315)
- Compile the PATH hooks for the uninstaller and guard machine PATH edits (#305)
- Recognize old copies and write the command line tools atomically (#306)
- **app**: Show each command line tools error once and label old copies (#306)
- **docs**: Describe the update of AppImage copies and propose ADR 0006 (#306)


### Documentation
- The installers include the CLI and the MCP server (#314)
- Describe the Windows installer PATH entry (#317)
- Describe the install command line tools action (#321)
- Accept ADR 0006 and name the second write exception in AGENTS.md (#306) (#327)


### Features
- Magnifier icons instead of A+ and A- for the zoom buttons (#302)
- Show token counts rounded on request (#301) (#323)
- Rounded token format and persisted setting (#309)
- Token format switch in the status bar (#311)
- **cli**: --rounded shows token counts as 1.55 M in text tables (#322)
- Ship the CLI and MCP server in every installer (#304) (#324)
- List the CLI and MCP server in bundle.externalBin (#312)
- Windows installer puts the install directory on the user PATH (#305) (#325)
- NSIS installer adds the install directory to PATH (#315)
- MSI WiX fragment adds the install directory to the user PATH (#316)
- Install the command line tools from the application (#306) (#326)
- **core**: Install and remove the command line tool links (#318)
- **app**: Commands and types for the command line tools (#319)
- **app**: Install command line tools action in the status bar (#320)


### Refactoring
- Route all token values through tokens() (#310)


## [0.10.0] — 2026-10-12

### Documentation
- Update CHANGELOG.md for v0.10.0


### Features
- Put every finding in proportion: share of all tokens and a context-size finding (#283)
- A finding for skills that are listed but only loaded through their files (#284)
- Say when an agent, command or skill names a skill that looks unused (#286)
- A finding for MCP servers whose static context is large and that are rarely called (#287)
- Copilot CLI reads session.usage_record when the session store has no rows (#280)
- Explain why the client's skill listing exceeds the computed baseline (#285)


## [0.9.1] — 2026-10-12

### Bug Fixes
- The event types of newer Copilot CLI versions are known (no warning)


## [0.9.0] — 2026-10-11

### Documentation
- A compatibility page that says what is stable (#274)
- Update CHANGELOG.md for v0.9.0


### Features
- The schema version in every machine-readable result (#273)


## [0.8.1] — 2026-10-11

### Bug Fixes
- Count typed skill commands as user triggers (#269)


## [0.8.0] — 2026-10-11

### Documentation
- Update CHANGELOG.md for v0.8.0


### Features
- A download section on the site (#256)
- A measured flag on every token count that can be an estimate (#246)
- Count a skill as used when its files are read or its scripts run (#260)
- An advice analysis with findings and their evidence (#261)
- An MCP prompt and a glossary resource for agents (#262)


## [0.7.0] — 2026-10-11

### Documentation
- ADR 0004 for the MCP server (#204)
- Accept the ADR
- ADR 0005 for the documentation site (#214)
- Accept the ADR
- The user guide (#216)
- US English spelling (license, canceled)
- One glossary for the application and the guide (#217)
- A shorter README that points to the guide
- Describe the documentation site in AGENTS.md
- Update CHANGELOG.md for v0.7.0


### Features
- Documentation site generator reading docs/ in place (#215)
- Buttons after the Helix button; check for updates as a link
- Agentlens-mcp binary with read-only analysis tools (#206, #207)
- Ship agentlens-mcp in the release archives and document it (#208, #209)
- Agentlens mcp-setup registers the MCP server in the clients (#211)
- The application as a live demo (#218)


### Refactoring
- Share the analysis entry points between the app and the new server (#205)


## [0.6.0] — 2026-10-11

### Documentation
- Update CHANGELOG.md for v0.6.0


### Features
- Status bar with the active version and a check for updates button (#224)
- Scalable interface and a readable bar chart (#226)
- Application command that exports a view to a file (#231)
- Export menu in the page header of every view (#232)
- CSV export for every analysis in the application (#234, #235)


### Refactoring
- Move the HTML report rendering to agentlens-core (#230)
- Move the CSV rows of every analysis to agentlens-core (#233)


## [0.5.0] — 2026-10-11

### Bug Fixes
- Count a session under two project directories once (#186)
- Refresh the overview sample after the OpenCode note changed
- Number the release 0.5.0 with a commit message bump


### Documentation
- Exact token counts (#184)
- Update CHANGELOG.md for v0.5.0


### Features
- The application on real data: faster loading, refresh, readable tables (#188)
- Check for updates and install them from the application
- Application layout with a sidebar, a glossary and help for the terms (#194)
- Count_tokens client with an on-disk cache (#182)
- --exact flag (#183)
- Read the legacy OpenCode JSON storage (#23)
- Import Copilot CLI OpenTelemetry traces (#140)
- Document and test the VS Code Copilot OTel export (#140)


## [0.4.0] — 2026-10-10


