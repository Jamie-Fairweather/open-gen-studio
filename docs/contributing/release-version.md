# Release version bumps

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

## Cutting a release

1. `bun run release:version <semver>`
2. Write `docs/release-notes/<semver>.md`, following the existing notes in [that folder](../release-notes/). The script reminds you when it's missing.
3. Commit as `chore: release <semver>`.
4. Build and pack: `bun run desktop:pack:msix` (Store) and/or `bun run desktop:build` (NSIS installer).

Don't bump dependency versions or runtime/engine pins as part of an app version bump.

## Release-day note

GitHub Actions CI runs the [quality gates](./README.md#quality-gates) on every push and PR to `dev` and `main`, so before cutting a release check that the latest run on the release commit is green. CI does not build, pack or publish anything: steps 1 to 4 above stay manual. Issue/PR templates are still deferred.
