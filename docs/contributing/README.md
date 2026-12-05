# Contributing guides

Practical how-tos for extending Open Gen Studio. Product words: [`CONTEXT.md`](../../CONTEXT.md). Product plan: [`docs/PLAN.md`](../PLAN.md) (what ships today, then what comes later; prefer these guides + `RecipeArch::ALL` / Creator `ARCHES` for code). Language cleanup list: [`language-pass.md`](./language-pass.md).

| Guide                                                            | When to use it                                                                                     |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| [Language pass](./language-pass.md)                              | What the structure grill changed in docs, and leftover UI                                          |
| [Coding standards](./coding-standards.md)                        | House rules - especially **IPC: Rust → Specta → TypeScript**                                       |
| [Desktop development](./desktop-dev.md)                          | Run/debug Tauri + Next locally; which check/test commands to use                                   |
| [Releases and version bumps](./release-version.md)               | Cut a signed release; bump the version (`bun run release:version`)                                 |
| [Release notes](../release-notes/)                               | Per-version markdown notes (`docs/release-notes/<semver>.md`)                                      |
| [Adding a model architecture](./adding-model-architectures.md)   | New Comfy graph family (`RecipeArch`): compiler, Creator form, LoRAs, Prompt Tools, upscale, tests |
| [Architecture catalog](./architecture-catalog.md)                | Checklist of shipped vs candidate arches (txt2img, edit, video)                                    |
| [Blueprint thumbnail prompts](../blueprint-thumbnail-prompts.md) | Example prompts (per-model dialect) for Official pack `thumbnail.png` files                        |
| [GPU support plan](../gpu-support-plan.md)                       | NVIDIA (modern + cu126), AMD, Intel — detection, portable selection, phased rollout                |
| [Dev notes: Specta → stable v2](./dev-notes-specta-v2.md)        | On **rc.25** + tauri-specta; bump to Specta **2.0 stable** when it ships                           |

## Local quality gates

No remote CI. Before a large change (or anytime you want a full local gate):

```bash
bun run check          # tsc + ESLint + Rust clippy + format check + app version check
bun run test           # Vitest: frontend helpers, hooks, components; scripts; doc links
bun run check:full     # check + all Rust tests + Vitest with the coverage floor
bun run ipc:check      # regenerate bindings; fail if frontend/lib/generated/ drifts
```

Pre-commit (husky) runs `lint:fix` (ESLint on `frontend`) + `typecheck` + lint-staged (Prettier, `cargo fmt`).

`bun run test:rust` runs every backend Rust test (`cargo test`) on every OS, including Windows. `backend/build.rs` embeds the Windows app manifest into test binaries too, so they no longer crash with `STATUS_ENTRYPOINT_NOT_FOUND`. Pass a filter after `--` to run a subset, e.g. `bun run test:rust -- recipe::`.

More guides will land here as needed (e.g. official blueprints-only, LoRA packs-only, prompt dialects).
