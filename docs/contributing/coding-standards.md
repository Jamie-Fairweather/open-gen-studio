# Coding standards

Conventions for this repo. Prefer small diffs that match existing style; this doc only covers house rules that are easy to miss.

Related: [Contributing guides](./README.md), [Adding a model architecture](./adding-model-architectures.md).

---

## IPC contracts (Rust → TypeScript)

**Rust is the source of truth** for types that cross the Tauri boundary (command args/returns and event payloads).

1. Define the type in Rust with `Serialize` / `Deserialize` (as needed) and `#[derive(specta::Type)]`.
2. Expose it via a `#[specta::specta]` command **or** register with `.typ::<T>()` in `commands::specta_builder()` (allowlists and stored JSON not in signatures). Event payloads go in `collect_events![…]` instead (see Typed events below).
3. Regenerate bindings:

   ```bash
   bun run ipc:types
   ```

4. Import from `@/lib/generated/bindings` (usually via `frontend/lib/host.ts` / `frontend/lib/arch.ts`). **Do not** hand-copy IPC shapes into TypeScript.

| Lives in Rust + generated TS                                                             | Stays TypeScript-only                                       |
| ---------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Commands + DTOs / enums (`RecipeArch`, `PromptFormat`, `DownloadSpec`, …)                | Prompt format **labels**, enhance modes                     |
| Named progress payloads (`JobProgress`, `CatalogProgress`, …)                            | Studio tab state, gallery helpers, Comfy sampler name lists |
| Per-arch tables (`RECIPE_ARCH_PROFILES`, `RECIPE_ARCH_DEFAULTS`; the Creator's `ARCHES`) |                                                             |

### Rules

- New commands: add the name to `commands.allow` in `backend/permissions/host.toml` as well as `collect_commands!`. Tauri refuses any command that list doesn't grant, and `commands::tests` fail until both lists match.
- Image bytes never cross IPC as a `Vec<u8>` argument (JSON number arrays are about four times the file's size). Take a `RawBody` (`commands/raw_body.rs`) and call the command from `lib/host` with `invokeWithImage` (`lib/host/raw-image.ts`), passing any other value as a header. Its generated binding has no arguments, so don't call it through `commands.*`. Judge the type and size with `image_bytes::image_extension`, never a file name.
- Prefer a named Rust struct over `serde_json::json!({…})` for anything the frontend listens to.
- Typed events: every host event derives `tauri_specta::Event` with `#[tauri_specta(event_name = "…")]`, is listed in `.events(collect_events![…])`, is emitted with `Event::emit`, and is listened to through the generated `events` in TypeScript (`frontend/lib/host/events.ts`), so each event name and payload lives in one place. Never emit with `tauri::Emitter` and a string name: `ipc::export_tests` fails on it, and on an event missing from `collect_events!`. Stage, status and kind fields are Rust enums (string unions in TypeScript), not free strings.
- Listening from React: add each `on…` promise to a `createListenerScope()` (`frontend/lib/host/listener-scope.ts`) and `dispose()` it in the effect cleanup. `listen` is async and cleanup is sync, so a plain `unlisten?.()` misses listeners that are still registering under StrictMode or hot reload.
- Prefer a Rust enum over duplicated string unions when the set is closed (`RecipeArch`, `PromptFormat`, `UpscaleKind`, …).
- Manifests on disk may still store free-form strings (e.g. `"arch": "flux"`); parse into the enum at the boundary (`RecipeArch::parse`).
- Do not commit hand-edits to `frontend/lib/generated/bindings.ts`.
- `serde_json::Value` / open maps: mark with `#[specta(type = specta_typescript::Any)]` or use `JsonValue` / `JsonMap` - Specta will stack-overflow if it tries to inline recursive `Value`.
- Specta, tauri-specta, `specta-serde` and `specta-typescript` are pinned to exact release-candidate versions in `backend/Cargo.toml` (`=2.0.0-rc.25` and `=0.0.12`). Newer RCs exist; there is no stable 2.0 yet. Bump all four together, run `bun run ipc:types`, read the `bindings.ts` diff for shape changes, then `bun run typecheck` and try a few commands in the app. Specta stack-overflows on a recursive `serde_json::Value` it tries to inline, which is why the `Any` rule above exists.

### Adding a field or enum variant

1. Change the Rust type (and `#[specta::specta]` / `.typ::<T>()` if new).
2. Run `bun run ipc:types`.
3. Update call sites / UI that need the new field.

---

## Recipe architectures

`RecipeArch` is the closed allowlist (Rust enum → generated TS union). Everything else about an arch lives in two Rust tables: `recipe::arch_profile` (`recipe/profile.rs`: label, model slots and default URLs, capabilities, LoRA family, prompt target, scheduler / clip-skip / v-pred flags, arch settings such as `clipType`, variants such as Flux.1 Schnell) and `recipe::arch_defaults` (`recipe/defaults.rs`: stock steps, CFG, sampler, …). The compiler reads them, and `bun run ipc:types` writes them to the bindings as `RECIPE_ARCH_PROFILES` and `RECIPE_ARCH_DEFAULTS`. The Creator's `ARCHES` ([`frontend/lib/creator-arches.ts`](../../frontend/lib/creator-arches.ts)) is built from those, never written by hand. Don't `match` on `RecipeArch` (or compare arch strings) for a per-arch fact: add a field to the profile.

When adding an arch, follow [Adding a model architecture](./adding-model-architectures.md): compiler + `RecipeArch` variant + profile and defaults rows + regenerate IPC types.

### Local checks

```bash
bun run check       # typecheck + lint + format check
bun run check:full  # also all Rust tests (cargo test) and the Vitest coverage floor
bun run ipc:check   # after IPC/DTO changes - fail if generated bindings drift
```

---

## Frontend

- Prefer existing `frontend/lib/host.ts` wrappers over raw `invoke` in components.
- Layers run one way: screens and the studio store use `frontend/lib/`, never the reverse. Code in `lib/` (outside its tests) may not import `components/`, except the stateless coss primitives in `components/ui`; ESLint (`no-restricted-imports`) enforces it. Code that writes into the store lives under `components/studio/`. The store holds data and actions only: import host functions and constants where they are used.
- Errors from the host or ComfyUI go through `notifyHostError` (`frontend/lib/host-error.ts`): it sorts them into a known kind (`frontend/lib/explain-error.ts`), says them in plain words with a next step, and adds Open logs / Copy diagnostics. Pass the caught value itself (`notifyHostError(e, "Couldn't save the LoRA")`), never `e.message`. Keep `notifyError` for the app's own messages (form checks and the like); ESLint refuses `notifyError(e.message)` and `notifyError(errorMessage(e))`. An error shown in place rather than as a toast (a failed row, an alert, an inline message) goes through `explainError` too: use `HostErrorDetails` / `HostErrorActions` (`frontend/components/shell/host-error-details.tsx`) or `FirstRunHostErrorAlert` for the buttons. On the Rust side, log raw ComfyUI payloads and return a short line (`generate/comfy_error.rs`).
- No floating promises (`@typescript-eslint/no-floating-promises` on all of `frontend/**`, and `void` doesn't count): await a promise, return it, or give it a rejection handler that shows the failure. When the called function already shows its own failure, end the call with `.catch(() => {})` and a short note saying so.
- Match neighboring file style (imports, naming, coss UI primitives).
- The React Compiler is on (`reactCompiler` in `frontend/next.config.ts`) and memoizes components and hooks at build time, so do not add `useMemo` / `useCallback` by default. Keep components pure (no writes to refs or outside state during render) so it can compile them.
- Exported functions and types (`type` / `interface` / `enum`) under `frontend/lib/**` and `frontend/components/**` need a JSDoc description (`jsdoc/require-jsdoc` + `require-description`). Say intent, an invariant, or a trap — not the name. Skip `components/ui` (coss wrappers) and `frontend/lib/generated`. Field-level comments only when a field is a trap.
- Accessibility: the full `jsx-a11y` recommended rule set runs on `frontend/**`. A handler on a wrapper that only catches keys or clicks bubbling up from real controls may disable its rule on that line, with a `--` reason. Key screens call `expectNoAxeViolations()` (`frontend/test/axe.ts`) in their tests; add one when you build a new screen or dialog.
- Every control has a name, and a card has one button (no nameless picture button beside it); a heading never sits inside a button.
- Reduced motion: slides, shakes, pulses and hover zooms take a `motion-safe:` or `motion-reduce:` variant. `frontend/app/reduced-motion.test.ts` checks the source for the common ones. Spinners can keep spinning.

---

## Rust

- Keep domain modules focused (`recipe/`, `blueprints/`, `prompt_tools/`, …); Specta command collection lives in `commands::specta_builder`, shared DTOs / export helpers in `ipc.rs`.
- Tauri commands: a plain `fn` command runs on the window's main thread, so anything that touches disk, network, child processes or the GPU is `pub async fn` and does its work inside `run_blocking(move || ...)` (`commands/util.rs`). Only instant commands (memory or one quick SQLite call) stay sync; `commands::tests` lists them and fails when a new sync command appears.
- `cargo fmt` via project format scripts / husky.
- Crate-public items (`pub` from `lib.rs` / `ipc`) need rustdoc. Result-returning public fns need `# Errors`. `unsafe` needs `# Safety`. `bun run lint:rust` / `missing_docs` enforces this.
- Clippy warnings fail the build: `bun run lint:rust` runs `cargo clippy --all-targets` with `-D warnings`. Fix the warning; when a lint really is wrong for one item, `#[allow(...)]` it there with a comment saying why.

---

## Docs

- Contributor how-tos live under `docs/contributing/`; the big picture is [How the app is built](./architecture.md). Product words follow [`CONTEXT.md`](../../CONTEXT.md), product intent [`PRODUCT.md`](../../PRODUCT.md), the visual system [`DESIGN.md`](../../DESIGN.md). What's next goes in [`docs/ROADMAP.md`](../ROADMAP.md), and leaves it once it ships.
- Change the docs in the same PR as the code they describe: a new model family updates the [architecture catalog](./architecture-catalog.md) and [`content/blueprints/README.md`](../../content/blueprints/README.md); a new or retired Official Blueprint updates both Blueprint tables (the README's and the manifest guide's), which a Vitest check compares with the manifests.
- Write docs in plain words and short sentences, and explain a technical term the first time it appears. Don't invent features, numbers or benchmarks.
- `docs/audit/` and `docs/release-notes/` are dated history: don't rewrite them.
