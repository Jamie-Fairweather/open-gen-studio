# Contributing guides

How to build, change and release Open Gen Studio. Product words (Blueprint, Catalog, Official / Mine, Installed / Not installed, Runtime, Job…) follow [`CONTEXT.md`](../../CONTEXT.md). What's planned next: [roadmap](../ROADMAP.md).

| Guide                                                            | When to use it                                                                                     |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| [Desktop development](./desktop-dev.md)                          | Set up your PC, run and debug the app, where data and logs live                                    |
| [How the app is built](./architecture.md)                        | The big picture: host, UI, data planes, ComfyUI runtime, subsystems, SQLite tables                 |
| [Coding standards](./coding-standards.md)                        | House rules, especially **IPC: Rust → Specta → TypeScript**                                        |
| [Adding a model architecture](./adding-model-architectures.md)   | A new model family (`RecipeArch`): compiler, profile, Creator, LoRAs, Prompt Tools, upscale, tests |
| [Architecture catalog](./architecture-catalog.md)                | Which model families ship, what each supports, and the candidates                                  |
| [GPU support](./gpu-support.md)                                  | How the ComfyUI build is picked for NVIDIA, AMD and Intel, and what is still untested              |
| [Releases and version bumps](./release-version.md)               | How merging into `rc` and `main` makes test builds and releases; where the version lives           |
| [Release notes](../release-notes/)                               | One Markdown file per release (`docs/release-notes/X.Y.Z.md`)                                      |
| [Official Blueprints](../../content/blueprints/README.md)        | The Blueprint manifest: models, license, license acceptance, smaller files, custom nodes, hashes   |
| [LoRA packs](../../content/loras/README.md)                      | The LoRA manifest: helper LoRAs and Mine packs                                                     |
| [Blueprint thumbnail prompts](../blueprint-thumbnail-prompts.md) | Example prompts for each Official Blueprint's `thumbnail.png`                                      |
| [MSIX / Microsoft Store](../../packaging/msix/README.md)         | Packing the unsigned Store package; [sideloading a test build](../local-sign.md)                   |
| [Decision records](../adr/)                                      | Short notes on why the Catalog, the Registry and chat's input storage are shaped as they are       |
| [Audits](../audit/README.md)                                     | Dated snapshots of past audits (history, not current docs)                                         |

## Branches and commits

- Work on `dev`: branch from it and open pull requests into it. `rc` and `main` are only for releases, and are merged into, never committed to by hand ([Releases](./release-version.md)).
- Use [Conventional Commits](https://www.conventionalcommits.org/) for every commit message and PR title, e.g. `feat: add image export` or `fix(generate): handle empty prompt`. commitlint checks commit messages; follow the same format in PR titles by hand. The commit types decide the next version number.
- Don't bump the version or push tags yourself. The release workflows do it.

## Quality gates

CI ([`.github/workflows/ci.yml`](../../.github/workflows/ci.yml)) runs the same checks as `bun run check`, `bun run test`, `bun run test:rust` and `bun run ipc:check`, split into jobs that only run when a pull request changes files they read:

| Job                      | Runs on                           | Checks                                                                                          | When                                                                                                                           |
| ------------------------ | --------------------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| What changed             | Ubuntu                            | [`scripts/ci-changes.mjs`](../../scripts/ci-changes.mjs) decides which jobs below run           | Every run                                                                                                                      |
| Format, version and docs | Ubuntu                            | Prettier, `release:check`, and the doc-link and Blueprint-table tests                           | Every run, docs-only changes included                                                                                          |
| Typecheck and ESLint     | Ubuntu                            | `typecheck`, `lint:frontend` (ESLint)                                                           | `frontend/`, `scripts/`, `content/`, `bun.lock`, the TS / ESLint / Vitest configs…                                             |
| Vitest (Windows, 1/3…)   | Windows, one job per shard (of 3) | `bun run test --shard=N/3`: all of Vitest, split across the shards                              | The same files as Typecheck and ESLint                                                                                         |
| Rust (Windows)           | Windows                           | `cargo fmt --check`, `lint:rust` (clippy), `test:rust`; the `ipc:check` diff when bindings move | `backend/`, `content/`, `rust-toolchain.toml`; the IPC check for `backend/src/`, the Cargo files and `frontend/lib/generated/` |
| CI result                | Ubuntu                            | Fails if any job above failed or was cancelled; a job skipped on purpose is fine                | Every run                                                                                                                      |

The path rules are a list at the top of `scripts/ci-changes.mjs`. A docs-only change (`*.md`, `docs/`, `LICENSE`, images) runs only the first two jobs and the result; the one exception is `docs/release-notes/`, which also runs the frontend jobs because a Vitest test reads the notes. Everything runs for a change to `package.json`'s scripts (they drive both halves), to `ci.yml` or the script itself, or to a file no rule knows; any other `package.json` change, such as a dependency bump, runs only the frontend jobs, plus the IPC check when Prettier or a Prettier plugin moves (the bindings are formatted with it). If a test starts reading files from a new place, add a rule for them. To see what a branch would run: `bun scripts/ci-changes.mjs --event pull_request --base <sha of the commit it branched from>`.

CI runs for pull requests into `dev`, and by hand: **Actions → CI → Run workflow** runs every job on the branch you pick, whatever changed, so use it for a full Windows pass on `dev` before a release if you want one. It doesn't run on pushes to `dev`, `rc` or `main`: every change reaches `dev` through a pull request that already ran CI, `rc` and `main` only ever take `dev` (and the release bot's version commits), and the automatic back-merge from `main` brings back only those version commits. `CI result` is the one check to require in branch protection.

Vitest runs on Windows, the platform the app ships for, split into shards that run side by side (`vitest run --shard=1/3`, `2/3`, `3/3`): each runs about a third of the test files, and together they run every file once. Runners are free for this public repository, so more shards only make it finish sooner (measured on Windows: the slowest of 2 shards took about 3 minutes, of 3 about 2¼); to change their number, edit the `shard` list in `ci.yml` (`scripts/ci-workflow.test.mjs` checks it is 1 to N). Typecheck and ESLint give the same result on any OS, so they run on Ubuntu, where setup takes seconds instead of a minute. The Vitest jobs keep a Bun cache on `D:`: with it, restoring and installing took 26–32s on Windows, against 22–53s without it, depending on the npm registry. The Rust job checks the IPC bindings without building the `export-ipc` program: the export test writes them to the folder in `OGS_IPC_EXPORT_DIR`, and CI formats and diffs them like `bun run ipc:check` does.

The Rust job restores a build cache that only [`rust-cache.yml`](../../.github/workflows/rust-cache.yml) saves, on `dev`: a pull request can only restore caches from its own branch, its base or `dev`, never from another pull request. It runs when `Cargo.lock`, a `Cargo.toml`, `rust-toolchain.toml`, `ci.yml`, a release workflow or `rust-cache.yml` itself changes on `dev`, weekly so the cache isn't deleted for lack of use, and by hand (**Actions → Rust cache → Run workflow**), which is worth doing after changing a cache setting. rust-cache puts every `CARGO*` and `RUST*` variable into the cache key, so the `env:` blocks of the two workflows must match (`scripts/ci-workflow.test.mjs` checks). A `CARGO*` or `RUST*` variable only one of them needs goes on a step instead.

CI builds and publishes nothing; releases come from the separate [RC](../../.github/workflows/release-rc.yml) and [release](../../.github/workflows/release.yml) workflows, which only build and publish: they don't run these checks again ([Releases](./release-version.md#quality-gates)). Merge a PR only when its `CI result` is green.

Run the same gates locally before a large change:

```bash
bun run check          # tsc + ESLint + Rust clippy + format check + app version check
bun run test           # Vitest: frontend helpers, hooks, components; scripts; doc links
bun run test:rust      # every backend Rust test (cargo test); add a filter after --, e.g. -- recipe::
bun run check:full     # check + all Rust tests + Vitest with the coverage floor
bun run ipc:check      # regenerate bindings; fail if frontend/lib/generated/ drifts
```

`bun run test` includes a check that every relative Markdown link in the repo points at a file that exists (`scripts/doc-links.mjs`), and that the Blueprint tables in the README and in `content/blueprints/README.md` match the shipped manifests (`scripts/doc-blueprints.test.mjs`). Move or rename a doc, or add or retire a Blueprint, and fix the links and tables in the same change.

Pre-commit (husky) runs `typecheck`, then lint-staged on staged files only: ESLint `--fix` on staged `frontend` JS/TS files, Prettier, and `cargo fmt` on staged Rust. lint-staged adds their fixes to the commit. commit-msg runs commitlint. The whole-tree lint runs in CI. Don't skip the hooks; fix what they flag.

`bun run test:rust` runs on every OS, including Windows: `backend/build.rs` embeds the Windows app manifest into the test binaries too, so they don't crash with `STATUS_ENTRYPOINT_NOT_FOUND`.

Dependabot ([`.github/dependabot.yml`](../../.github/dependabot.yml)) opens weekly update PRs against `dev` for npm packages (`bun.lock`), Rust crates and GitHub Actions. Minor and patch bumps come as one grouped PR per ecosystem; major bumps come one PR each. Packages that must move together get their own group: `next` with `eslint-config-next`, React with its types, and Vitest with `@vitest/*`. Dependabot waits 7 days after a release before offering it.

Dependabot only offers patch bumps for the Tauri family (the `tauri` and `tauri-build` crates, `tauri-plugin-*`, and `@tauri-apps/*` on npm). `tauri build` fails unless the `tauri` crate and `@tauri-apps/api` share a minor version, so move the family's minors by hand in one PR. It also skips the exact-pinned specta crates, `windows` minors and `dirs` majors (these move with Tauri), and the TypeScript, ESLint and `@types/node` majors, which are blocked for now. Edit the `ignore` lists in the config when one of those is unblocked.
