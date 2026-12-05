# Releases and version bumps

Releases are made by merging branches. Nobody bumps a version or pushes a tag by hand:

| Push or merge to                | What happens                                                                                                                                                                                              |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `dev`                           | Normal work. No release.                                                                                                                                                                                  |
| `rc` (merge `dev` into `rc`)    | The [RC workflow](../../.github/workflows/release-rc.yml) releases the next release candidate, e.g. `0.3.0-rc.1`, then `-rc.2`… as a GitHub **pre-release**. Install-only: it never updates.              |
| `main` (merge `rc` into `main`) | The [release workflow](../../.github/workflows/release.yml) releases the full version, e.g. `0.3.0`, signed, as the **Latest** release. Installed copies offer it. Then `main` is merged back into `dev`. |

## The flow

1. Work on `dev` as usual, with [Conventional Commits](https://www.conventionalcommits.org/) (commitlint checks them). The commit types decide the next version.
2. **For a test build**, merge `dev` into `rc` and push. The RC workflow works out the version, writes it into the code, commits `chore(release): X.Y.Z-rc.N`, tags `vX.Y.Z-rc.N`, checks the version files agree (`release:check`), builds the NSIS installer and publishes it as a pre-release. Its notes start with a line saying it's a test build, then `docs/release-notes/X.Y.Z.md` when that exists, else notes made from the commits since the previous release tag.
3. Fix what testing finds on `dev` and merge into `rc` again for the next RC.
4. **Before merging to `rc`**, write `docs/release-notes/X.Y.Z.md` on `dev` (see [the existing notes](../release-notes/)). The release candidates show it too, so it gets read before the release. It's optional: without it, the notes are made from the commits.
5. **For the release**, merge `rc` into `main` and push. The release workflow commits `chore(release): X.Y.Z`, tags `vX.Y.Z`, checks the version files agree, builds the signed installer with its updater files and publishes the release straight away (not a draft) with `latest.json`. Installed copies offer the update from then on.
6. The same workflow then merges `main` back into `dev` (`chore(release): back-merge vX.Y.Z into dev`), so `dev` carries the released version. If that merge can't be done by itself, see [If a back-merge PR appears](#if-a-back-merge-pr-appears).
7. For the Store, pack as before: `bun run desktop:pack:msix`.

### How the version is worked out

[`scripts/next-version.mjs`](../../scripts/next-version.mjs) looks at the commits since the last stable tag `vA.B.C`:

| Commits since the last release                               | Next version (from `0.2.2`) | From `1.4.2` |
| ------------------------------------------------------------ | --------------------------- | ------------ |
| Any `feat`                                                   | `0.3.0`                     | `1.5.0`      |
| Only `fix`, `perf` and other types                           | `0.2.3`                     | `1.4.3`      |
| A breaking change (`feat!:`, or a `BREAKING CHANGE:` footer) | `0.3.0` (minor below 1.0)   | `2.0.0`      |

- On `rc` the version is `<that>-rc.N`, with N one above the highest `v<that>-rc.N` tag that exists. If a `feat` lands after a fix-only RC, the next RC moves to the new minor and starts again at `-rc.1`.
- On `main` it is normally the version of the newest RC it merged (never less than the commits say).
- Merge commits and the bot's own `chore(release): …` commits don't count. When nothing else landed since the last release tag on that branch (the last RC or release on `rc`, the last release on `main`), the workflow skips with "Nothing to release".
- `main` refuses a version whose tag already exists.

### What the bot commits and tags

Each release adds one commit, by `github-actions[bot]`, on `rc` or `main`: `chore(release): <version>`. It holds only the version written into the files below (`bun run release:version`). It is tagged `v<version>`. The workflow pushes the commit and the tag together, and only once the build has passed, so a failed build leaves no tag behind. Pushes made with the workflow's `GITHUB_TOKEN` don't start other workflows, so the bot's push doesn't release again.

If someone pushes to the branch while a release builds, the bot's push is refused and nothing is released. The run started by that push releases instead.

### If a back-merge PR appears

When `main` can't be merged into `dev` by itself (a conflict, or `dev` refused the push), the back-merge job opens a pull request **`main → dev`** titled `chore(release): back-merge vX.Y.Z into dev` and finishes with a warning instead of failing; the release is already out. Merge that PR by hand (as a merge commit, not a squash), keeping the released version in the version files. Until it's merged, `dev` still holds the previous version, which is fine: `bun run release:check` only needs every file to agree.

### Re-runs and overrides

Both workflows can be started by hand from the Actions tab (**Release candidate** or **Release → Run workflow**), on their own branch only:

- **Re-run.** Leave the version empty. If the last run tagged the commit but didn't publish the release, it builds and publishes that version again. If the release already exists, or nothing new landed, it skips. **Re-run failed jobs** on a failed run works too.
- **Override.** Type a version such as `1.0.0` to release that instead of the worked-out one. On `rc` it is the base (the run releases `1.0.0-rc.N`), and the RCs after it stay on that base until it is released, so you only type it once. It must be a plain `X.Y.Z` above the last release.

### Branch protection

The bot pushes straight to `rc` and `main`, and the back-merge pushes to `dev`. Don't protect those branches in a way that blocks `github-actions[bot]` from pushing, or add it to the bypass list. If `dev` refuses the bot, every back-merge becomes a PR. For that PR to open, **Settings → Actions → General → Allow GitHub Actions to create and approve pull requests** must be on.

## Set up once

### The signing secrets

In the GitHub repo, open **Settings → Secrets and variables → Actions** and add two repository secrets:

| Secret                               | Value                                    |
| ------------------------------------ | ---------------------------------------- |
| `TAURI_SIGNING_PRIVATE_KEY`          | The private key (the whole file's text). |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Its password.                            |

The release workflow stops at its first step, naming what's missing, when either is absent. RCs don't need them: they are built without updater files.

### The `rc` branch

`rc` was created from `dev`. If it's ever deleted, create it again from `dev` (`git push origin origin/dev:refs/heads/rc`). That push releases an RC if there is new work since the last tag.

## Where the version lives

The app version (not dependency versions) is written in several files. The workflows change it with `bun run release:version <semver>`; never edit it by hand. `bun run release:check` (part of `bun run check`) fails when the files disagree, and `packaging/msix/pack.ps1` refuses to pack until they agree.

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

Don't bump dependency versions or runtime/engine pins as part of a release.

### Version format

SemVer with no `v` prefix: `0.3.0`, or a release candidate such as `0.3.0-rc.1`.

The MSIX package version is derived from it, never set by hand (the `Version` in `packaging/msix/Package.appxmanifest` stays `0.0.0.0`, and `identity.json` can't override it):

| App version  | MSIX version | Store upload?                                                        |
| ------------ | ------------ | -------------------------------------------------------------------- |
| `0.3.0`      | `0.3.0.0`    | Yes                                                                  |
| `0.3.0-rc.2` | `0.3.0.2`    | No. Sideload only (`desktop:pack:msix:local`). Store packs refuse it |

Partner Center needs the last part of an MSIX version to be 0, so a pre-release can't go to the Store. Its trailing number becomes the MSIX revision. A sideloaded pre-release (`0.3.0.2`) sorts above its release (`0.3.0.0`), so uninstall it before installing the release.

## How updates reach people

- **Direct download (NSIS installer).** The app checks for updates itself. About 10 seconds after startup, and from **Settings → About → Check for updates**, it reads `latest.json` from the release GitHub marks **Latest** (`plugins.updater.endpoints` in `backend/tauri.conf.json`). That is never a pre-release, so RCs are never offered. When a newer version is listed, it offers it. **Install and restart** downloads the installer and checks its signature against the public key in `plugins.updater.pubkey`. It writes the open session, runs the installer and quits; the installer then opens the new version. If a GPU job or download is running, the app asks first and waits until it finishes. **Skip this version** stops the launch check offering that version (Check for updates still shows it).
- **Release candidates** never check. The app sees that its own version has a pre-release part (a `-`; `UpdateChannel::Prerelease` in `backend/src/updater.rs`), and Settings → About says it's a test build. Install the next RC, or the release, from its GitHub page by hand.
- **Microsoft Store (MSIX).** The Store updates it. The app never checks: Rust detects the MSIX package (`app_paths::is_msix_packaged`), and `desktop:pack:msix` builds without updater files (`packaging/tauri.unsigned.conf.json`).
- **Dev builds** (`bun run desktop`) never check.

The signature is a minisign key pair made with `tauri signer generate`. The public key is in `tauri.conf.json`. Jamie keeps the private key and its password in a password vault; nothing else needs them. A build without the private key can't make an update installed copies will accept. Don't change the public key: copies already installed only trust the one they shipped with.

Only Authenticode code signing is left out, so SmartScreen may warn on first install. Updates aren't affected: the updater checks its own signature.

## Local fallback

When the workflow can't run, build and upload by hand:

1. `bun run release:version <semver>`, commit it as `chore(release): <semver>` and tag it `v<semver>`.
2. Set `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in your shell (PowerShell: `$env:TAURI_SIGNING_PRIVATE_KEY = "…"`).
3. `bun run desktop:build`
4. `bun scripts/release-notes.mjs <semver> --since v<last release> --out release-notes.md` (it uses `docs/release-notes/X.Y.Z.md` when that exists, also for `X.Y.Z-rc.N`).
5. `bun scripts/release-manifest.mjs --assemble --repo Jamie-Fairweather/open-gen-studio --notes release-notes.md`. This writes the installer (renamed without spaces), its `.sig`, `latest.json` and `notes.md` to `release-assets/`.
6. Push the commit and tag, make a release from the tag on GitHub, upload the three files from `release-assets/` (not `notes.md`, which is the release text) and publish it.

`bun run desktop:build` fails without the private key because `bundle.createUpdaterArtifacts` is on. For an unsigned local test build, use `bun run desktop:build:unsigned`. It makes no updater files, so it can't be released as an update.

## First release check (manual)

Do this once, with the secrets in place:

1. Merge `dev` into `rc`. Install the RC from its pre-release. Settings → About should say it's a test build that doesn't check for updates.
2. Merge `rc` into `main`. Check the release is published as Latest with the installer, its `.sig` and `latest.json`, and that `dev` got the back-merge commit.
3. Once there are two releases with the updater (0.2.2 has none), open an installed copy of the older one. About 10 seconds after startup it should offer the new version with its release notes. **Settings → About → Check for updates** should find it too.
4. Start an image, then press **Install and restart**: it should ask to install after the job. Say yes; once the job ends it downloads, closes, runs the installer and opens again as the new version (Settings → About shows it).
5. Check that the prompt you typed and the gallery are as you left them.

## Quality gates

The [CI workflow](../../.github/workflows/ci.yml) runs the [quality gates](./README.md#quality-gates) on every PR into `dev`, Windows included (the Rust job, and Vitest in parallel shards). It doesn't run on pushes to `dev`, `rc` or `main`: everything on `rc` and `main` comes from `dev`, where each change was checked on its PR.

So the RC and release workflows are about getting the build out fast: they only work out and write the version, check the version files agree (`release:check`), build, sign, publish, tag and back-merge. They don't run `bun run check`, Vitest or the Rust tests again. The build still compiles everything, so a broken build stops the release. Before merging into `rc` or `main`, check that the PRs merged into `dev` since the last release were green. For a full pass of every check on `dev` first (on Windows for the Rust job and Vitest), run CI by hand on `dev` (**Actions → CI → Run workflow**), which runs every job whatever changed.

The release build restores a warm Rust cache: [`rust-cache.yml`](../../.github/workflows/rust-cache.yml) runs the same `tauri build` on `dev` (without the installer step) and saves the release-profile dependencies under the `release-windows` key, which `rc` and `main` can restore, as well as the Windows Bun cache. The release workflows only restore them. rust-cache puts every `CARGO*` and `RUST*` variable into the cache key, so the release job's `env:` and that job's must match (`scripts/release-workflows.test.mjs` checks). CI never builds, packs or publishes anything; only the release workflows do. Issue/PR templates are still deferred.
