# 0013: Code signing of the Windows installer

- Status: Proposed (waiting for the owner's decision)
- Context: PBI #419, Feature #416; macOS signing and notarization is #531
- See also: [releasing.md](../releasing.md) (macOS signing), [updater.md](../updater.md) (updater key), [download.md](../guide/download.md)

All prices, terms and Windows behavior below were read on **2026-12-27** from the linked pages. A statement marked *unverified* has no such source. **Nobody tried any of it**: no Windows machine, certificate or signing account was used.

## Context

The macOS installer is signed and notarized. The Windows installer is not: `docs/guide/download.md` tells the user to choose *More info* and *Run anyway* in SmartScreen. The Windows build comes from `GravionLabs/ci` (`.github/workflows/tauri-app.yml`, actions `tauri/installers` and `rust/release-binary`); none of the three has an input for a Windows signature. Release packages for Windows are one NSIS setup program (application plus the sidecars `agentlens.exe` and `agentlens-mcp.exe`) and an unsigned CLI zip. Updates are signed with the Tauri updater key, which proves the origin to the application, not to Windows.

The repository does not record the owner's country. This ADR assumes a private person in Central Europe (EU or Switzerland; the commit time zone); please correct it if wrong. GravionLabs is a GitHub user account; no registered legal entity is assumed.

### What a user sees, signed or not

| | Unsigned (today) | Signed (any option below) |
| --- | --- | --- |
| SmartScreen, when the downloaded setup program is run | "Windows protected your PC"; the user must choose *Run anyway*; an organization policy can block it | The same kind of warning until reputation builds, but with the verified publisher name |
| When the warning stops | Once the file hash has enough downloads; every new release starts again from zero | Once reputation is built; it can carry over between releases signed with the same identity |
| Smart App Control (Windows 11) | Blocks an unsigned file without a positive reputation; [no bypass for one app](https://support.microsoft.com/en-us/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003), only turning the feature off | If the cloud check is inconclusive, a valid signature from a trusted provider lets the app run |

**No signature removes the SmartScreen warning at once.** Microsoft's [SmartScreen reputation](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation) page (updated 2026-08-17): "EV certificates no longer bypass SmartScreen", and there is "no exact threshold, but it can take several weeks and hundreds of clean installs from a wide audience". Microsoft's [code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options) page (updated 2026-11-10) says the same of Artifact Signing: no instant SmartScreen trust. AgentLens has a small audience today (0 stars, 0 forks), so reputation may take long.

### Which files need a signature

| File | Where it is made | Signed by |
| --- | --- | --- |
| Setup program (NSIS) | `tauri build` | Tauri's bundler, after it built the installer |
| Application `.exe` | `tauri build` | the bundler, after it patched the bundle type into the binary (a signature applied earlier would be broken) |
| Sidecars `agentlens.exe`, `agentlens-mcp.exe` | built by `tauri/installers` before `tauri build` | the bundler (it skips a sidecar that is already signed) |
| NSIS uninstaller | inside the installer | the bundler (`!uninstfinalize`) |
| NSIS plugin DLLs, third party | inside the installer | the bundler |
| `agentlens.exe`, `agentlens-mcp.exe` of the CLI zip | `rust/release-binary`, a separate build in the `build` job | a new step between *Build* and *Package* |

The bundler behavior is read from `tauri-bundler` at `tauri-cli-v2.12.6` (`bundle.rs`, `bundle/windows/nsis/mod.rs`), the version this repository locks. It signs when `bundle.windows.signCommand` (or a certificate thumbprint) is set ([Tauri: Windows signing](https://v2.tauri.app/distribute/sign/windows/)). A custom command also works for cloud keys.

### Order of the release steps

1. CLI: build, **sign** both programs, zip, write the archive's `.sha256`.
2. Installers: build the sidecars, then `tauri build`, which **signs** the sidecars, the application, the plugins and uninstaller and last the setup program.
3. The **updater signature** (`.sig`, `latest.json`): `tauri build` makes it after bundling, so it covers the signed setup program. A setup program signed afterwards would need a new `.sig` and a new `latest.json`, or every update fails.
4. `publish`: **`SHA256SUMS`** over the uploaded (signed) assets.
5. `publish`: the **attestation** of `SHA256SUMS`.

Steps 3 to 5 need no change if signing happens inside steps 1 and 2. Every signature needs a timestamp, or it stops being valid with the certificate (Artifact Signing certificates live three days).

## Options

Common to every signing option: `tauri-app.yml` gets an input (for example `sign-windows`), declares the new secrets, and passes them only on the default branch and `release/**`, never on a pull request, as for `sign-macos`. `tauri/installers` gets the matching inputs, exports them after `pnpm install`, sets `bundle.windows.signCommand` and checks the result (`signtool verify /pa`). `rust/release-binary` gets the signing step for the CLI archive, so the `build` job needs the same branch condition and secrets. `release.yml` sets `sign-windows: true`, and `docs/releasing.md` describes secrets and rotation.

One release signs 12 files (table above: 1 setup, 1 application, 2 sidecars, 1 uninstaller, 5 plugin DLLs, 2 CLI programs; 7 if the plugins are skipped). The repository published 17 releases in the 30 days before 2026-12-27.

### 1. A paid signature

**1a. Microsoft Artifact Signing** (formerly Azure Trusted Signing)

- **Cost:** about $9.99 a month (about $120 a year), 5,000 signatures a month in the Basic tier, not prorated ([code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options), [pricing](https://azure.microsoft.com/en-us/pricing/details/artifact-signing/), [FAQ](https://learn.microsoft.com/en-us/azure/artifact-signing/faq)). Needs a paid Azure subscription; free, trial and sponsored ones are not supported.
- **Identity check:** **the owner cannot pass it as a private person.** "Individual developers must be located in the United States or Canada" ([quickstart](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart), updated 2026-11-20). Organizations in the EU and Switzerland can, with a registered legal entity (validation takes 1 to 30 business days).
- **Key:** in Microsoft's service (FIPS 140-3 level 3); never handed out; certificates live three days.
- **Secrets:** `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` of an app registration with the role *Artifact Signing Certificate Profile Signer*; endpoint, account and profile name are not secret. A federated (OIDC) login without the client secret needs `id-token: write` in both jobs (*unverified* with Tauri's signing command).
- **Workflow:** `signCommand` calls `signtool` with Microsoft's client library or `artifact-signing-cli`; the CLI job can use [`azure/artifact-signing-action`](https://github.com/azure/artifact-signing-action). The smallest change of all signing options.
- **User:** the "Signed" column of the table above, with the owner's or organization's verified name as publisher; the SmartScreen warning stays until reputation builds (sources there).

**1b. A code signing certificate from a certificate authority**

- **Cost:** two examples.
  - Certum *Open Source Code Signing in the Cloud*: $58 ([store](https://certum.store/open-source-code-signing-on-simplysign.html); the page names no period, one year is *unverified*), 5,000 signatures a month.
  - SSL.com IV (individual validation): $129 a year for the [certificate](https://www.ssl.com/products/software-integrity/code-signing/iv/) plus [eSigner cloud signing](https://www.ssl.com/guide/esigner-pricing-for-code-signing/) from $180 a year (240 signatures, then $1 each). That covers one release a month; at the pre-1.0 pace (about 200 signatures a month) the $765 tier (100 a month plus overage) or the $1,575 tier (300 a month) applies.
- **Identity check:** a private person can pass both. Certum issues the open source certificate only to individuals and asks for an ID check (automatic, or an ID document), a utility bill and the project's public URL ([required documents](https://support.certum.eu/en/code-signing-required-documents/)). SSL.com asks for a government-issued ID. Publisher name: the person's legal name (Certum prefixes "Open Source Developer"). Certificates last at most 458 to 460 days.
- **Key:** in the authority's cloud HSM (or on a hardware token, which a GitHub-hosted runner cannot use).
- **Secrets:** SSL.com: user name, password, credential id and TOTP secret ([`esigner-codesign`](https://github.com/SSLcom/esigner-codesign)). Certum: account plus a one-time code from the SimplySign phone app; **unattended signing in CI is *unverified*** and probably needs a workaround.
- **Workflow:** `signCommand` calls the authority's signing tool, which `tauri/installers` must install; the same in `rust/release-binary`.
- **User:** the "Signed" column of the table above, with the person's name as publisher; the SmartScreen warning stays until reputation builds, also with this certificate (sources there).

### 2. A free certificate for open-source projects: SignPath Foundation

- **Cost:** free for open-source projects ([signpath.org](https://signpath.org/)).
- **Identity check:** none of a person; the Foundation reviews the *project* and may refuse it. A private person in the owner's country can apply.
- **Key:** on SignPath's HSM. The certificate is issued to **SignPath Foundation**, which Windows then names as the publisher, not GravionLabs or the owner.
- **Secrets:** `SIGNPATH_API_TOKEN`; organization id, project and policy slugs are not secret.
- **Terms against this repository** ([terms](https://signpath.org/terms.html)):

| Condition | This repository |
| --- | --- |
| OSI-approved license, no commercial dual licensing, no proprietary component | Met for the project (`MIT OR Apache-2.0`; the Helix repository is Apache-2.0). Licenses of all third-party dependencies were not audited |
| Own binaries only, built from own source; upstream files are not signed with the project's certificate | The `signCommand` must skip the NSIS plugin DLLs |
| Maintained, already released, function described | Met |
| Reputation: "we cannot sign binaries based on source code that nobody knows" | **Risk:** public since 2026-10, 0 stars, 0 forks |
| Verifiable build (GitHub-hosted runners for the GitHub integration) | Met |
| Multi-factor authentication for SignPath and GitHub, named roles | To confirm by the owner |
| "Code signing policy" with the SignPath credit and a privacy statement on home and download page | Missing |
| Product name and version set in the file metadata | To check |
| Uninstall facility; no system changes without warning | Met (uninstaller; `PATH` and client configuration only on request) |
| **Every release needs manual approval** | Changes the release from automatic to waiting for a click |

- **Workflow:** [`signpath/github-action-submit-signing-request`](https://docs.signpath.io/trusted-build-systems/github) signs an uploaded GitHub artifact, which fits the CLI zip. It does not fit `tauri build`: the application is patched during bundling and the installer contains the files, and SignPath's documentation names no NSIS deep signing (*unverified*). So either a `signCommand` that submits each file as its own request (six approvals per release: five files of `tauri build` and one for the CLI programs), or two passes with a re-made updater signature. **The largest change of all signing options.**
- **Effect on the shared CI:** `tauri-app.yml` gets the input, the secret and the branch condition; the `build` job uploads the programs, submits them and packages the signed result; `tauri/installers` gets a `signCommand` that submits to SignPath (or the second pass with `tauri signer sign` and a rewritten `latest.json`); both jobs wait for the approval, so their timeouts must allow it.
- **User:** the "Signed" column of the table above, with "SignPath Foundation" as publisher; the SmartScreen warning stays until reputation builds (sources there; how much reputation the shared Foundation certificate already has is *unverified*).

### 3. No signature, documented as a known limit of 1.0

- **Cost:** none. **Identity check, key, secrets:** none. **Effect on `tauri-app.yml` and `tauri/installers`:** none.
- **User:** the SmartScreen warning at every new version, and a block without bypass where Smart App Control is on. `SHA256SUMS` and the build provenance attestation stay the way to verify a download.
- Precedent: GravionLabs/poimen ships its Windows installer unsigned and documents that.

## The SmartScreen instruction of the download page

`docs/guide/download.md` says: "on Windows choose More info and Run anyway in SmartScreen on first start". Against Microsoft's documentation this holds only in part:

- The warning appears when the **downloaded setup program is run**, not at the first start of the application.
- *Run anyway* is not available where **Smart App Control** blocks the file, or where an organization policy blocks it.
- The button *More info* is *unverified*: no Microsoft page read here quotes the dialog.

Proposed correction (a follow-up, not part of this ADR): "The Windows installer is not signed. When you run the setup program, Windows may show *Windows protected your PC*; choose *More info*, then *Run anyway*. On a Windows 11 PC with Smart App Control on, or where your organization blocks unrecognized apps, the installer cannot be run; Smart App Control has no exception for a single app. Verify the download first, see *Verify the download*." The same limit applies to the programs of the CLI zip as far as Smart App Control is concerned (it checks every executable).

## Decision

**Recommendation, waiting for the owner:** ship 1.0 **unsigned** (option 3), correct the download page, and apply to **SignPath Foundation** once the project has users it can show.

- Signing does not remove the warning at once, so for a new project the first releases look much the same with and without it (a publisher name appears).
- The easiest paid service (1a) is closed to a private person outside the US and Canada.
- SignPath costs nothing but may refuse a project without reputation today, and needs an approval per release and the most workflow work.

If Smart App Control blocks or the unknown publisher must be solved **before** 1.0, take 1b with SSL.com IV and eSigner: it is the paid variant a private person can pass and that has a documented unattended sign-in.

## Consequences

Of the recommendation: no new cost, account or secret; Windows users keep the warning, and some cannot install at all; the question is reopened when the project applies to SignPath. A signed release later starts building reputation only then.

Follow-up PBIs by option (none is created by this ADR):

- **1a, Artifact Signing** (needs a legal entity first):
  - docs: register the legal entity and the Artifact Signing account for Windows signing
  - ci: sign Windows installers and CLI programs with Artifact Signing (GravionLabs/ci)
  - build: turn on Windows signing in the release workflow
  - docs: describe Windows signing and its secrets in releasing.md and correct the download page
- **1b, certificate:**
  - spike: prove unattended Windows signing with the chosen certificate authority
  - ci: sign Windows installers and CLI programs with a cloud certificate (GravionLabs/ci)
  - build: turn on Windows signing in the release workflow
  - docs: describe Windows signing and its secrets in releasing.md and correct the download page
- **2, SignPath:**
  - docs: add the code signing policy and privacy statement to the site
  - chore: apply to SignPath Foundation
  - spike: sign the NSIS installer's files through SignPath with a manual approval
  - ci: sign Windows installers and CLI programs through SignPath (GravionLabs/ci)
  - docs: describe Windows signing in releasing.md and correct the download page
- **3, unsigned:**
  - docs: correct the SmartScreen instruction and name the Windows signature as a known limit of 1.0
