# Adding a model architecture

An **architecture** (`arch`) is a graph family the recipe compiler knows how to build at generate time - for example `z-image`, `flux`, or `sdxl`. Blueprints (recipes) pick an `arch`; the Rust compiler emits Comfy API JSON from that recipe plus live User Mode settings.

**Closed id set:** `RecipeArch` in Rust (`backend/src/recipe/arch_id.rs`), exported to TypeScript via Specta (`frontend/lib/generated/bindings.ts`). Manifests still store a string; parse with `RecipeArch::parse` / `isRecipeArch`.

**Creator metadata** (slots, default URLs, capabilities) is separate - still authored in `ARCHES` inside [`lib/creator-arches.ts`](../../lib/creator-arches.ts). That is product data, not an IPC DTO. See [Coding standards](./coding-standards.md).

**Best copy target:** `z-image` - compiler `backend/src/recipe/arch/z_image.rs`, official recipe `content/blueprints/z-image-turbo/`, Creator entry in `lib/creator-arches.ts`.

Related: [`architecture-catalog.md`](./architecture-catalog.md) (shipped vs candidates), [`PLAN.md`](../PLAN.md), [`content/blueprints/README.md`](../../content/blueprints/README.md), [`content/loras/README.md`](../../content/loras/README.md).

---

## Mental model

| Piece                      | Role                                                          |
| -------------------------- | ------------------------------------------------------------- |
| **`RecipeArch`**           | Closed allowlist (Rust enum → generated TS union)             |
| **Manifest `arch` string** | On-disk / IPC field; must parse as `RecipeArch` to generate   |
| **Rust compiler**          | `recipe::compile` matches on `RecipeArch`                     |
| **Creator `ARCHES`**       | Per-arch UI metadata - slots, defaults, capabilities          |
| **`lib/arch.ts`**          | Re-exports generated `RECIPE_ARCHES` for pickers              |
| **Official blueprint**     | Optional package under `content/blueprints/<id>/`             |
| **LoRA variants**          | Packs declare per-arch files; stack filtered by active `arch` |
| **Prompt tools**           | Map `arch` → prompt dialect (`PromptTarget`)                  |

Supported today: `z-image`, `krea2`, `flux`, `flux2`, `ideogram4`, `sdxl`, `sd15`, `pony`, `qwen-image`, `illustrious`, `sd3.5`, `chroma`.

Flow type is `txt2img` only for v1.

---

## Checklist (do in this order)

1. Design the Comfy API graph and model **roles**.
2. Add a `RecipeArch` variant in `arch_id.rs` (serde + specta renames).
3. Add `backend/src/recipe/arch/<name>.rs` with `finish_recipe` (LoRA + upscale wiring).
4. Register the module in `arch/mod.rs` and the match arm in `recipe/mod.rs`.
5. Add the arch's row to `arch_defaults` in `defaults.rs` (size, steps, CFG or guidance, sampler/scheduler, USDU steps/denoise), taken from its official ComfyUI template.
6. Upscale / refine: `upscale_tail.rs` reads the same row; update `refine-controls.tsx` if needed.
7. Run **`bun run ipc:types`** so `frontend/lib/generated/bindings.ts` picks up the new `RecipeArch` variant.
8. Creator UI: add an `ARCHES` entry in `lib/creator-arches.ts` (id typed as `RecipeArch`). Run `bun run ipc:types` so `RECIPE_ARCHES` regenerates from Rust.
9. Prompt tools: extend `PromptTarget::resolve` if needed (new dialect only if needed).
10. Optional: official recipe + LoRA variants; update READMEs.
11. Add compile tests in `recipe/tests.rs`; an official Blueprint is also checked by `recipe/shipped_tests.rs`.

**Minimum viable (generate works):** steps 2–4 + any user/official manifest with that `arch`.  
**Product-complete:** all of 1–11.

LoRA “Add pack” uses `RECIPE_ARCHES` - no separate `ARCH_OPTIONS` list.

---

## 1. Design the graph

Before writing code, freeze:

- **Loaders** - UNET + CLIP + VAE, DualCLIP, Checkpoint, custom sampling, etc.
- **Model roles** - strings the compiler looks up via `model_by_role` / `model_by_roles` (e.g. `unet`, `text_encoder`, `vae`, `t5`/`clip_l`, `checkpoint`). Prefer roles over raw Comfy class names in the manifest. A role is matched exactly: a manifest without it fails with "recipe missing model with role …" (there is no guessing by folder).
- **Conditioning** - positive-only + `ConditioningZeroOut`, real negative text, Flux guidance, etc.
- **Sampler path** - classic `KSampler` vs custom guider / scheduler nodes (Flux.2, Ideogram 4).
- **Capabilities** - `negative` and `loras` flags on the recipe. Refine (upscale) works on every arch, so it has no flag.
- **Custom nodes** - prefer Comfy core. If you need a pack, list it in the Official manifest's `customNodes[]` as `{ name, repo, commit }` (a full commit SHA, never a branch) so install clones it at that commit. Blueprints users add can't install custom nodes.

Official role cheat sheet: [`content/blueprints/README.md`](../../content/blueprints/README.md).

---

## 2. `RecipeArch` + Rust compiler

### Enum variant

In `backend/src/recipe/arch_id.rs`, add a variant with matching serde/specta renames, extend `ALL` / `as_str` / `parse`.

### New compiler module

Add `backend/src/recipe/arch/<name>.rs` with `compile_<name>(manifest, values)`.

Pattern (from Z-Image):

1. Resolve models by role.
2. Read live values (`prompt`, `width`, `height`, `seed`, `steps`, `cfg` / `guidance`, …).
3. Build a `serde_json::json!({ ... })` Comfy API graph with stable string node ids.
4. Call **`finish_recipe`** so LoRAs and the shared upscale tail rewire correctly.

```rust
finish_recipe(
    graph,
    values,
    manifest,
    ("1", 0),           // model source (UNET / checkpoint MODEL output)
    ("2", 0),           // clip source
    &[("7", "model")],  // nodes that consume MODEL (post-LoRA rewire)
    &[("4", "clip")],   // nodes that consume CLIP
    UpscaleWiring {
        vae: ("3", 0),
        decode_id: "9",
        save_id: "10",
        // UsduSampling::Guider(...) for Flux.2 / Ideogram-style custom sampling
        sampling: UsduSampling::KSampler {
            model_from: ("8", "model"),
            positive: ("4", 0),
            negative: ("5", 0),
        },
    },
)?;
```

If the arch uses a **guider** path for Ultimate SD Upscale, use `UsduSampling::Guider` (see `flux2.rs` / `ideogram4.rs`). Point `scheduler_id` at the base scheduler node: the tail clones it at upscale steps and tile size and feeds USDU the low half of `SplitSigmasDenoise`, never the base schedule (that starts at pure noise). The scheduler must take `steps` / `width` / `height` inputs.

### Register

**`backend/src/recipe/arch/mod.rs`** - `mod` + `pub(crate) use`.

**`backend/src/recipe/mod.rs`** - match on `RecipeArch` (error string comes from `RecipeArch::supported_list()`).

### Stock defaults (one table)

**`backend/src/recipe/defaults.rs`** - `arch_defaults` is the only place an arch's stock settings live. Copy them from the arch's official template in [Comfy-Org/workflow_templates](https://github.com/Comfy-Org/workflow_templates).

- Compilers read steps / CFG / guidance / size through `steps_val`, `cfg_val`, `guidance_val` and `size_val` (live value, else the Blueprint's `defaults`, else the table). Don't hard-code fallbacks in a compiler.
- `synthetic_controls` (`controls.rs`) shows **Guidance** instead of CFG when the row has `guidance`.
- `sampler_name` / `scheduler_name` (`values.rs`) take the Studio's Sampler / Scheduler pick (`values.sampler` / `values.scheduler`), else the manifest's, else the row. Always call them with `values`, never read `manifest.sampler` in a compiler.
- `synthetic_controls` offers a **Scheduler** pick only when `RecipeArch::uses_named_scheduler` (`arch_id.rs`) is true. An arch with its own scheduler node (Flux.2, Ideogram 4) must be listed there.
- The upscale tail reads `usdu_steps`, `usdu_denoise` and `size` (tile edge) from the row.
- `bun run ipc:types` writes the table to `bindings.ts` as `RECIPE_ARCH_DEFAULTS`; the Creator (`lib/creator-arches.ts`) and `lib/host/upscale.ts` read it from there.

Only touch `lib/comfy-samplers.ts` if Comfy exposes a **new** sampler/scheduler name the UI must list.

### Regenerate IPC types

```bash
bun run ipc:types
```

This regenerates `bindings.ts` (and `RECIPE_ARCHES` from `RecipeArch::ALL`, `RECIPE_ARCH_DEFAULTS` from `arch_defaults`).

---

## 3. Creator page (recipe form)

Creator Mode authors recipes without embedding Comfy.

**`lib/creator-arches.ts`**

1. `ArchId` is already `RecipeArch` - no union edit once the generated type + `RECIPE_ARCHES` are updated.
2. Add a full `ArchDef` to `ARCHES`:

| Field                   | Purpose                                                                                     |
| ----------------------- | ------------------------------------------------------------------------------------------- |
| `id` / `label`          | Arch id and display name                                                                    |
| `slots[]`               | Model inputs: `role`, `path` (library folder), `label`, `required`, optional `defaultUrl`   |
| `sampler` / `scheduler` | Written into the saved manifest (`...stockSettings(id)` reads them from Rust)               |
| `capabilities`          | `negative`, `loras`                                                                         |
| `usesGuidance`          | Optional - Flux-style guidance UI                                                           |
| `defaults`              | `...stockDefaults(id)` (size, steps, cfg/guidance from Rust) plus arch keys (`clipType`, …) |

`creator-panel.tsx` only hosts the form - usually no change. Slots/roles must match what the Rust compiler expects.

---

## 4. Official blueprint (optional)

Ship a package under `content/blueprints/<blueprint-id>/`:

```
manifest.json    # required - includes "arch": "your-arch"
thumbnail.png    # optional
```

Folders starting with `_` are ignored (e.g. `_example`). Resources are already bundled via `backend/tauri.conf.json`.

Update the supported-`arch` table in [`content/blueprints/README.md`](../../content/blueprints/README.md).

---

## 5. LoRA support

LoRAs are a **shared library**, not blueprint `models[]`. Generate resolves the stack with `resolve_stack_for_generate(…, &manifest.arch, …)` and the compiler inserts `LoraLoader` nodes via `finish_recipe` / `finish_with_loras`.

| Touchpoint                | Change                                                                                                                  |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Compiler                  | Call `finish_recipe` with correct model/clip consumers                                                                  |
| `lib/creator-arches.ts`   | New `ARCHES` entry; `bun run ipc:types` refreshes `RECIPE_ARCHES`                                                       |
| `content/loras/README.md` | Document the new `arch`                                                                                                 |
| Official / user packs     | Optional: `{ "arch": "your-arch", "filename", "path", "url" }` variant (plus `triggerWords` when that file has its own) |

Enable `capabilities.loras: true` on recipes that should show the LoRA stack.

---

## 6. Prompt tools (Image to Prompt & Enhance)

The arch→target map lives in one place: **`backend/src/prompt_tools/types.rs`** - `PromptTarget::resolve` (prefer matching on `RecipeArch::parse`). The panels keep the target on `auto` and send the active Image Blueprint's arch with each run, so the host picks the target; the "Auto" chip names the arch (`promptTargetOptions` in `lib/prompt-tools.ts`).

If the arch needs a **new dialect**, add a `PromptTarget` variant + `#[derive(Type)]`, dialect text in `prompts.rs`, UI labels in `PROMPT_TARGETS`, then `bun run ipc:types`. If it fits an existing dialect, only extend `PromptTarget::resolve` (and its test).

---

## 7. Upscale / Refine

| File                                 | What                                                               |
| ------------------------------------ | ------------------------------------------------------------------ |
| `backend/src/recipe/defaults.rs`     | `usdu_steps` / `usdu_denoise` / `size` (tile edge) in the arch row |
| `backend/src/recipe/upscale_tail.rs` | USDU wiring; guider sigmas                                         |
| `lib/host/upscale.ts`                | `defaultUsduSteps` / `defaultUsduDenoise` read the generated row   |
| `components/refine-controls.tsx`     | `turboArch` caution                                                |

---

## 8. Tests and docs

**`backend/src/recipe/tests.rs`** - add `compiles_<arch>_graph` (and USDU/guider cases if applicable).

**`backend/src/recipe/shipped_tests.rs`** compiles every `content/blueprints/*/manifest.json` as the Studio opens it, with a two-LoRA stack, and with each upscaler (SR, Ultimate SD Upscale, SUPIR), and checks each graph with `graph_check.rs`: every link must point at an existing node and output of the right type, and every node must feed the `SaveImage`. It also fails when an arch has no shipped Blueprint. So once your arch has an official Blueprint it is covered. If the compiler emits a node class the check doesn't know, add its outputs and link inputs to `node_spec` in `graph_check.rs`.

Keep README / PLAN tables in sync. No database migration - recipes and LoRA packs are files.

---

## Touchpoint index

| Area                    | Paths                                                                                                        |
| ----------------------- | ------------------------------------------------------------------------------------------------------------ |
| Allowlist enum          | `backend/src/recipe/arch_id.rs` → `bun run ipc:types` → `frontend/lib/generated/bindings.ts` + `lib/arch.ts` |
| Creator metadata        | `lib/creator-arches.ts` (`ARCHES`)                                                                           |
| Compiler                | `backend/src/recipe/arch/*`, `recipe/mod.rs`                                                                 |
| Finish / LoRA / upscale | `recipe/upscale_tail.rs`, `recipe/lora.rs`                                                                   |
| Controls / values       | `recipe/controls.rs`, `recipe/values.rs`                                                                     |
| Official recipes        | `content/blueprints/<id>/manifest.json`                                                                      |
| LoRA packs              | `content/loras/<pack>/manifest.json`                                                                         |
| Prompt tools            | `lib/prompt-tools.ts`, `prompt_tools/types.rs`, `prompts.rs`                                                 |
| USDU defaults UI        | `lib/host/upscale.ts`, `components/refine-controls.tsx`                                                      |
| IPC standards           | [`coding-standards.md`](./coding-standards.md)                                                               |
| Tests                   | `backend/src/recipe/tests.rs`                                                                                |

---

## End-to-end example: `z-image`

| Step            | Location                                            |
| --------------- | --------------------------------------------------- |
| Enum            | `RecipeArch::ZImage` (`"z-image"`)                  |
| Compiler        | `arch/z_image.rs` → `finish_recipe`                 |
| Dispatch        | `recipe/mod.rs` match                               |
| Creator         | `ARCHES` entry with unet / text_encoder / vae slots |
| Official recipe | `content/blueprints/z-image-turbo/`                 |
| LoRAs           | Variants with `"arch": "z-image"`                   |
| Prompt tools    | Maps to `zImageKrea`                                |
| Upscale         | Denoise 0.15, steps cap 8                           |
| Tests           | `compiles_z_image_graph`                            |

**Secondary reference:** `flux` - DualCLIP, `usesGuidance: true`, PromptTarget `Flux`.  
**Checkpoint family:** `sdxl` / `sd15` share `compile_checkpoint`; `pony` is the same path plus `CLIPSetLastLayer` (−2).

---

## Common pitfalls

- Adding a compiler without a `RecipeArch` variant → generate rejects the arch.
- Forgetting `bun run ipc:types` / `RECIPE_ARCHES` → Creator/LoRA pickers miss the id.
- Creator slots/roles that don’t match `model_by_role` → “recipe missing model”.
- Skipping `finish_recipe` → LoRAs and Refine never rewire.
- Updating only TS or only Rust prompt-target maps → Auto dialect disagrees.
- Guider arches wired as `UsduSampling::KSampler` (or a `scheduler_id` that is not the base scheduler) → USDU breaks.
- Hand-editing `frontend/lib/generated/bindings.ts` → overwritten on next export.
