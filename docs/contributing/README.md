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
| [Decision records](../adr/)                                      | Short notes on why the Catalog and Registry are shaped the way they are                            |
| [Audits](../audit/README.md)                                     | Dated snapshots of past audits (history, not current docs)                                         |

## Branches and commits

- Work on `dev`: branch from it and open pull requests into it. `rc` and `main` are only for releases, and are merged into, never committed to by hand ([Releases](./release-version.md)).
- Use [Conventional Commits](https://www.conventionalcommits.org/) for every commit message and PR title, e.g. `feat: add image export` or `fix(generate): handle empty prompt`. commitlint checks commit messages; follow the same format in PR titles by hand. The commit types decide the next version number.
- Don't bump the version or push tags yourself. The release workflows do it.

## Quality gates

CI ([`.github/workflows/ci.yml`](../../.github/workflows/ci.yml)) runs the same checks as `bun run check`, `bun run test`, `bun run test:rust` and `bun run ipc:check`, split into jobs that only run when a pull request changes files they read:

| Job                      | Runs on | Checks                                                                                 | When                                                                                                                         |
| ------------------------ | ------- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| What changed             | Ubuntu  | [`scripts/ci-changes.mjs`](../../scripts/ci-changes.mjs) decides which jobs below run  | Every run                                                                                                                    |
| Format, version and docs | Ubuntu  | Prettier, `release:check`, and the doc-link and Blueprint-table tests                  | Every run, docs-only changes included                                                                                        |
| Frontend (Windows)       | Windows | `typecheck`, `lint:frontend` (ESLint), `bun run test` (all of Vitest)                  | `frontend/`, `scripts/`, `content/`, `bun.lock`, the TS / ESLint / Vitest configs…                                           |
| Rust (Windows)           | Windows | `lint:rust` (clippy), `cargo fmt --check`, `test:rust`; `ipc:check` when bindings move | `backend/`, `content/`, `rust-toolchain.toml`; `ipc:check` for `backend/src/`, the Cargo files and `frontend/lib/generated/` |
| CI result                | Ubuntu  | Fails if any job above failed or was cancelled; a job skipped on purpose is fine       | Every run                                                                                                                    |

The path rules are a list at the top of `scripts/ci-changes.mjs`. A docs-only change (`*.md`, `docs/`, `LICENSE`, images) runs only the first two jobs and the result; the one exception is `docs/release-notes/`, which also runs the frontend job because a Vitest test reads the notes. Everything runs for a change to `package.json` (its scripts drive both halves), to `ci.yml` or the script itself, or to a file no rule knows; and for every push to `main` (releases come from there). If a test starts reading files from a new place, add a rule for them. To see what a branch would run: `bun scripts/ci-changes.mjs --event pull_request --base <sha of the commit it branched from>`.

CI runs for pull requests into `dev` and `main`, pushes to `main`, and by hand: **Actions → CI → Run workflow** runs everything on the branch you pick. It doesn't run on pushes to `dev`: every change there came through a pull request that already ran CI, and the automatic back-merge from `main` brings commits `main` already checked. `CI result` is the one check to require in branch protection.

CI builds and publishes nothing; releases come from the separate [RC](../../.github/workflows/release-rc.yml) and [release](../../.github/workflows/release.yml) workflows, which run the same checks again before they build. Merge a PR only when its `CI result` is green.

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
