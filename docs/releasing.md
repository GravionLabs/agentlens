# Releasing: code signing

The manual checks of a release are in the [release checklist](release-checklist.md).

## macOS: signing and notarization

The macOS installer (`.dmg`, and the `.app` inside it and in the update package, Apple silicon only) is signed with the
team's Developer ID Application certificate and notarized. `release.yml` asks for it with `sign-macos: true`; the work
is done by the shared workflow `GravionLabs/ci/.github/workflows/tauri-app.yml` and the action `tauri/installers`
(GravionLabs/ci#305). Tauri signs the application and its sidecars (`agentlens`, `agentlens-mcp`) with the hardened
runtime, which notarization requires. The ticket is stapled to the app. This is separate from the updater key (see
[updater.md](updater.md)). The standalone CLI archive `agentlens-aarch64-apple-darwin.tar.gz` is not signed.

## Secrets

Repository secrets (Settings, Secrets and variables, Actions):

| Secret | Content |
| --- | --- |
| `APPLE_CERTIFICATE` | the Developer ID Application certificate with its private key, exported as `.p12`, base64 (`base64 -i cert.p12`) |
| `APPLE_CERTIFICATE_PASSWORD` | the password of that `.p12` |
| `APPLE_SIGNING_IDENTITY` | e.g. `Developer ID Application: Name (TEAMID)` |
| `APPLE_API_ISSUER` | the issuer id of the App Store Connect API key |
| `APPLE_API_KEY` | the key id |
| `APPLE_API_KEY_CONTENT` | the text of the `.p8` file; the workflow writes it to a temporary file and sets `APPLE_API_KEY_PATH` |

`release.yml` passes them with `secrets: inherit`. No pull request workflow reads them: `ci.yml`, `app.yml`,
`windows-installer.yml` and `pages.yml` build without secrets and `release.yml` has no `pull_request` trigger.

### One certificate and one API key for the team

The certificate and the API key belong to the team, not to this app: the same values sign and notarize every GravionLabs
app (created in GravionLabs/poimen#791). The `.p12`, its password and the `.p8` are kept in the owner's password
manager; the private key and the `.p8` cannot be downloaded again. This app needs no App ID or provisioning profile.

### Rotation

- Certificate (valid for five years, or after a leak): create a new Developer ID Application certificate at
  developer.apple.com (Account Holder only), export a password-protected `.p12`, then set `APPLE_CERTIFICATE`,
  `APPLE_CERTIFICATE_PASSWORD` and, when the name changed, `APPLE_SIGNING_IDENTITY` in every repository that signs.
  Revoke the old certificate only after a leak: Gatekeeper can then reject the apps already signed with it.
- API key: create a new team key at App Store Connect (Users and Access, Integrations, Team Keys, role Developer), set
  `APPLE_API_KEY`, `APPLE_API_KEY_CONTENT` and `APPLE_API_ISSUER`, then revoke the old key.
- Set a secret from a file without showing it: `base64 -i cert.p12 | gh secret set APPLE_CERTIFICATE` and
  `gh secret set APPLE_API_KEY_CONTENT < AuthKey_<id>.p8`.
- Check with a dispatch (see below) and the manual check.

## Behavior

- A push to `main` and a dispatch on `main` or `release/**` sign and notarize. A dispatch on any other branch builds
  the macOS bundle unsigned and never reads the Apple secrets.
- A signing run without a complete set of secrets fails before the build, so no unsigned macOS bundle is published.
- After the build the action runs `codesign --verify --deep --strict` on the app, checks the hardened runtime, and runs
  `xcrun stapler validate` and `spctl -a -vv`.

## Manual check

1. `gh workflow run release.yml --ref release/next` (a dry run, version `0.0.<run number>`, no release). The run must be
   green and its log must show the verify step passing.
2. On a Mac that never ran the application: download the `.dmg` (of the dry run's artifact or of a real release), open it,
   copy the app, start it. No Gatekeeper warning may appear. `spctl -a -vv /Applications/AgentLens.app` says `accepted`,
   `source=Notarized Developer ID`.
3. `codesign --verify --strict /Applications/AgentLens.app/Contents/MacOS/agentlens` (and `agentlens-mcp`) passes, and
   the symbolic links of *Install command line tools* still start them.

## Windows

The Windows installer is not signed (see [#419](https://github.com/GravionLabs/agentlens/issues/419)), so SmartScreen
warns on first start.

### The test of the installer

`windows-installer.yml` builds the setup and checks that installing and uninstalling it leaves the rest of the user
`PATH` alone (#443, #463). It costs about six minutes of a Windows runner, so it runs only for:

| When | Why |
| --- | --- |
| a release, before `release.yml` builds anything, also in a dry run | nothing is published when it fails |
| a pull request that changes `src-tauri/windows/`, `scripts/stage-sidecars.ps1`, the part `bundle` of `tauri.conf.json` or `tauri.bundle.conf.json`, or the workflow | `scripts/app-changes.mjs` has the list |
| the label `build:installers` on a pull request | once, for its present head; to repeat it, remove the label and set it again (triage role) |
| `gh workflow run windows-installer.yml --ref <branch>`, or `app.yml` | by hand |

The release pull request and a push to `release/**` do not run it. To know before the merge, set the label on the
release pull request.
