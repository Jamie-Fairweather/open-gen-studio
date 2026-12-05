# Contributing guides

Practical how-tos for extending Open Gen Studio. Product words: [`CONTEXT.md`](../../CONTEXT.md). Product plan: [`docs/PLAN.md`](../PLAN.md) (what ships today, then what comes later; prefer these guides + `RecipeArch::ALL` / Creator `ARCHES` for code). Language cleanup list: [`language-pass.md`](./language-pass.md).

| Guide                                                            | When to use it                                                                                     |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| [Language pass](./language-pass.md)                              | What the structure grill changed in docs, and leftover UI                                          |
| [Coding standards](./coding-standards.md)                        | House rules - especially **IPC: Rust → Specta → TypeScript**                                       |
| [Desktop development](./desktop-dev.md)                          | Run/debug Tauri + Next locally; which check/test commands to use                                   |
| [Releases and version bumps](./release-version.md)               | How merging into `rc` and `main` makes RCs and releases; where the version lives                   |
| [Release notes](../release-notes/)                               | Per-version markdown notes (`docs/release-notes/<semver>.md`)                                      |
| [Adding a model architecture](./adding-model-architectures.md)   | New Comfy graph family (`RecipeArch`): compiler, Creator form, LoRAs, Prompt Tools, upscale, tests |
| [Architecture catalog](./architecture-catalog.md)                | Checklist of shipped vs candidate arches (txt2img, edit, video)                                    |
| [Blueprint thumbnail prompts](../blueprint-thumbnail-prompts.md) | Example prompts (per-model dialect) for Official pack `thumbnail.png` files                        |
| [GPU support plan](../gpu-support-plan.md)                       | NVIDIA (modern + cu126), AMD, Intel — detection, portable selection, phased rollout                |
| [Dev notes: Specta → stable v2](./dev-notes-specta-v2.md)        | On **rc.25** + tauri-specta; bump to Specta **2.0 stable** when it ships                           |

## Quality gates

CI ([`.github/workflows/ci.yml`](../../.github/workflows/ci.yml)) runs on `windows-latest` for every push and pull request to `dev` and `main`: `bun run check`, `bun run test`, `bun run test:rust` and `bun run ipc:check`. It builds and publishes nothing (releases come from the separate [release workflow](../../.github/workflows/release.yml), see [Releases and version bumps](./release-version.md)). Merge a PR only when its run is green.

Run the same gates locally before a large change (or anytime you want a full local gate):

```bash
bun run check          # tsc + ESLint + Rust clippy + format check + app version check
bun run test           # Vitest: frontend helpers, hooks, components; scripts; doc links
bun run check:full     # check + all Rust tests + Vitest with the coverage floor
bun run ipc:check      # regenerate bindings; fail if frontend/lib/generated/ drifts
```

Pre-commit (husky) runs `typecheck`, then lint-staged on staged files only: ESLint `--fix` on staged `frontend` JS/TS files, Prettier, and `cargo fmt` on staged Rust. lint-staged adds their fixes to the commit. The whole-tree lint runs in CI.

Dependabot ([`.github/dependabot.yml`](../../.github/dependabot.yml)) opens weekly update PRs against `dev` for npm packages (`bun.lock`), Rust crates and GitHub Actions. Minor and patch bumps come as one grouped PR per ecosystem; major bumps come one PR each. Keep `@tauri-apps/api` (npm) and the `tauri` crate on the same minor version when merging them.

`bun run test:rust` runs every backend Rust test (`cargo test`) on every OS, including Windows. `backend/build.rs` embeds the Windows app manifest into test binaries too, so they no longer crash with `STATUS_ENTRYPOINT_NOT_FOUND`. Pass a filter after `--` to run a subset, e.g. `bun run test:rust -- recipe::`.

More guides will land here as needed (e.g. official blueprints-only, LoRA packs-only, prompt dialects).
