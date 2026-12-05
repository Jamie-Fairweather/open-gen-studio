# Releases and version bumps

The app version (not dependency versions) is written in several files. Change it with the script, never by hand:

```bash
bun run release:version 0.3.0
```

It writes the new version into every site below and refuses a version the MSIX package can't carry. `bun run release:check` (part of `bun run check`) fails when the sites disagree, and `packaging/msix/pack.ps1` refuses to pack until they agree.

| File                      | Field                                        | Notes                                              |
| ------------------------- | -------------------------------------------- | -------------------------------------------------- |
| `package.json`            | `"version"`                                  | Root npm/bun package                               |
| `backend/tauri.conf.json` | `"version"`                                  | Shown in installers / Tauri                        |
| `backend/Cargo.toml`      | `[package] version`                          | Rust crate `open-gen-studio`                       |
| `backend/Cargo.lock`      | `name = "open-gen-studio"` package `version` | Only the `[[package]]` block for `open-gen-studio` |
| `frontend/lib/legal.ts`   | `APP_VERSION_FALLBACK`                       | Settings → About fallback when Tauri isn't there   |
| `README.md`               | status badge and "Early development" note    | Near the top                                       |
| `PRODUCT.md`              | "Early product" note                         |                                                    |

The list lives in `VERSION_SITES` in [`scripts/release-version.mjs`](../../scripts/release-version.mjs). Add a new site there, not here only.

## Version format

Use SemVer with no `v` prefix: `0.3.0`, or a pre-release such as `0.3.0-beta.1`.

The MSIX package version is derived from it, never set by hand (the `Version` in `packaging/msix/Package.appxmanifest` stays `0.0.0.0`, and `identity.json` can't override it):

| App version    | MSIX version | Store upload?                                                        |
| -------------- | ------------ | -------------------------------------------------------------------- |
| `0.3.0`        | `0.3.0.0`    | Yes                                                                  |
| `0.3.0-beta.2` | `0.3.0.2`    | No. Sideload only (`desktop:pack:msix:local`). Store packs refuse it |

Partner Center needs the last part of an MSIX version to be 0, so a pre-release can't go to the Store. A pre-release must end in a number (`-beta.1`, `-rc.3`); that number becomes the MSIX revision, so keep it rising across a release's pre-releases. A sideloaded pre-release (`0.3.0.2`) sorts above its release (`0.3.0.0`), so uninstall it before installing the release.

## How updates reach people

- **Direct download (NSIS installer).** The app checks for updates itself. About 10 seconds after startup, and from **Settings → About → Check for updates**, it reads `latest.json` from the newest published GitHub release (`plugins.updater.endpoints` in `backend/tauri.conf.json`). When a newer version is listed, it offers it. **Install and restart** downloads the installer and checks its signature against the public key in `plugins.updater.pubkey`. It writes the open session, runs the installer and quits; the installer then opens the new version. If a GPU job or download is running, the app asks first and waits until it finishes. **Skip this version** stops the launch check offering that version (Check for updates still shows it).
- **Microsoft Store (MSIX).** The Store updates it. The app never checks: Rust detects the MSIX package (`app_paths::is_msix_packaged`), and `desktop:pack:msix` builds without updater files (`packaging/tauri.unsigned.conf.json`).
- **Dev builds** (`bun run desktop`) never check.

The signature is a minisign key pair made with `tauri signer generate`. The public key is in `tauri.conf.json`. Jamie keeps the private key and its password in a password vault; nothing else needs them. A build without the private key can't make an update installed copies will accept. Don't change the public key: copies already installed only trust the one they shipped with.

Only Authenticode code signing is left out, so SmartScreen may warn on first install. Updates aren't affected: the updater checks its own signature.

## Set up once: the signing secrets

In the GitHub repo, open **Settings → Secrets and variables → Actions** and add two repository secrets:

| Secret                               | Value                                    |
| ------------------------------------ | ---------------------------------------- |
| `TAURI_SIGNING_PRIVATE_KEY`          | The private key (the whole file's text). |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Its password.                            |

The release workflow stops at its first step, naming what's missing, when either is absent.

## Cutting a release

1. `bun run release:version <semver>`
2. Write `docs/release-notes/<semver>.md`, following the existing notes in [that folder](../release-notes/). The script reminds you when it's missing. Both the GitHub release and the in-app update dialog show it, without its `# <version>` heading and `**Released:**` line.
3. Commit as `chore: release <semver>` and push it.
4. Tag that commit and push the tag:

   ```bash
   git tag v<semver>
   git push origin v<semver>
   ```

   That starts the [release workflow](../../.github/workflows/release.yml). You can also start it by hand from the Actions tab (**Release → Run workflow**); it then releases the version the chosen branch holds.

5. The workflow refuses a tag that isn't `v` + the app version, a version that differs between files (`bun run release:check`), and missing release notes. Then it runs `bun run check` and `bun run test`, builds the signed NSIS installer and makes a **draft** release named after the version. The draft holds the installer, its `.sig` and `latest.json`.
6. Check the draft on GitHub (notes, the three files), then **Publish release**. Installed copies offer the update from then on.
7. For the Store, pack as before: `bun run desktop:pack:msix`.

Installed copies read the release GitHub marks **Latest**, which is never a draft or a release ticked **Set as a pre-release**. So:

- A version like `0.3.0-beta.1` published normally is offered to every direct-download user.
- Tick **Set as a pre-release** to keep a version from being offered at all.

Don't bump dependency versions or runtime/engine pins as part of an app version bump.

### Local fallback

When the workflow can't run, build and upload by hand:

1. Set `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in your shell (PowerShell: `$env:TAURI_SIGNING_PRIVATE_KEY = "…"`).
2. `bun run desktop:build`
3. `bun scripts/release-manifest.mjs --assemble --repo Jamie-Fairweather/open-gen-studio`. This writes the installer (renamed without spaces), its `.sig`, `latest.json` and `notes.md` to `release-assets/`.
4. Make a release with the tag `v<semver>` on GitHub. Upload the three files from `release-assets/` (not `notes.md`, which is the release text), then publish it.

`bun run desktop:build` fails without the private key because `bundle.createUpdaterArtifacts` is on. For an unsigned local test build, use `bun run desktop:build:unsigned`. It makes no updater files, so it can't be released.

### First release check (manual)

Do this once, with the secrets in place:

1. Cut `0.3.0-beta.1` with the workflow, publish the draft, and install it from its installer.
2. Cut `0.3.0-beta.2` the same way and publish it (not as a pre-release, see above).
3. Open the installed beta 1. About 10 seconds after startup it should offer version `0.3.0-beta.2` with the release notes. **Settings → About → Check for updates** should find it too.
4. Start an image, then press **Install and restart**: it should ask to install after the job. Say yes; once the job ends it downloads, closes, runs the installer and opens again as beta 2 (Settings → About shows the version).
5. Check that the prompt you typed and the gallery are as you left them.

## Quality gates

The [CI workflow](../../.github/workflows/ci.yml) runs the [quality gates](./README.md#quality-gates) on every push and PR to `dev` and `main`, so before cutting a release check that the latest CI run on the release commit is green. CI never builds, packs or publishes anything; only the release workflow above does. Issue/PR templates are still deferred.
