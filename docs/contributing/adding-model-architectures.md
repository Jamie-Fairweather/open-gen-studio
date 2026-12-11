# Adding a model architecture

An **architecture** (`arch`) is a graph family the recipe compiler knows how to build at generate time - for example `z-image`, `flux`, or `sdxl`. Blueprints (recipes) pick an `arch`; the Rust compiler emits Comfy API JSON from that recipe plus live User Mode settings.

**Closed id set:** `RecipeArch` in Rust (`backend/src/recipe/arch_id.rs`), exported to TypeScript via Specta (`frontend/lib/generated/bindings.ts`). Manifests still store a string; parse with `RecipeArch::parse` / `isRecipeArch`.

**Everything else about an arch** is one row in `recipe::arch_profile` (`backend/src/recipe/profile.rs`: label, model slots and default URLs, capabilities, LoRA family, prompt target, scheduler / clip-skip / v-pred flags, arch settings such as `clipType`, variants such as Flux.1 Schnell) plus one row in `recipe::arch_defaults` (`defaults.rs`: stock settings). The compiler reads both; `bun run ipc:types` writes them to the bindings as `RECIPE_ARCH_PROFILES` / `RECIPE_ARCH_DEFAULTS`, and the Creator's `ARCHES` (`frontend/lib/creator-arches.ts`) is built from them. See [Coding standards](./coding-standards.md).

**Best copy target:** `z-image` - compiler `backend/src/recipe/arch/z_image.rs`, profile row in `profile.rs`, official recipe `content/blueprints/z-image-turbo/`.

Related: [`architecture-catalog.md`](./architecture-catalog.md) (shipped vs candidates, and what each arch can do), [How the app is built](./architecture.md), [`content/blueprints/README.md`](../../content/blueprints/README.md), [`content/loras/README.md`](../../content/loras/README.md).

---

## Mental model

| Piece                      | Role                                                                                   |
| -------------------------- | -------------------------------------------------------------------------------------- |
| **`RecipeArch`**           | Closed allowlist (Rust enum → generated TS union)                                      |
| **Manifest `arch` string** | On-disk / IPC field; must parse as `RecipeArch` to generate                            |
| **`arch_profile`**         | One row per arch: slots, capabilities, LoRA family, prompt target, flags, settings     |
| **`arch_defaults`**        | One row per arch: stock steps / CFG / guidance / sampler / size / USDU                 |
| **Rust compiler**          | `recipe::compile` matches on `RecipeArch` to pick a graph and passes it the profile    |
| **Creator `ARCHES`**       | Built from the two generated tables, one row per arch and per variant                  |
| **`frontend/lib/arch.ts`** | Re-exports the generated tables; `loraVariantFor`, `archLabel`                         |
| **Official blueprint**     | Optional package under `content/blueprints/<id>/`                                      |
| **LoRA variants**          | Packs declare per-arch files; a model loads its own or its LoRA family's (SDXL / Pony) |
| **Prompt Tools**           | `promptTarget` in the profile (read by `PromptTarget::resolve`)                        |

Supported today: `z-image`, `krea2`, `flux`, `flux2`, `flux3`, `ideogram4`, `ideogram4.6`, `sdxl`, `sd15`, `pony`, `qwen-image`, `illustrious`, `sd3.5`, `chroma`, `moss-image`, `ernie-image`, `qwen-image-2.1`.

Flow types are `txt2img`, `img2img`, `inpaint` and `edit` (`RecipeFlow` in `recipe/img2img.rs`). Any recipe can start from an image (a Vary): a job that sends `values.img2img` compiles as img2img, and `finish_recipe` does the work for every arch, so a new arch only has to name its empty latent and its sampler in `RecipeWiring`. A Blueprint whose `flowType` is `img2img` always needs a start image.

Inpaint and outpaint (`recipe/inpaint.rs`) ride on the same request: a Vary with a painted mask (`maskPath`) or an `outpaint` repaints only that part, and the result comes back at the start image's own size (plus the outpaint). The start image is padded with `ImagePadForOutpaint` for the border's mask (with its feathering) and with `PadImageNode` in mirror mode for the border's pixels, so the new border starts from the picture's mirrored edge (`ImagePadForOutpaint`'s flat grey when the outpaint's `edgeFill` is `plain`), the mask laid over the pad's border mask (`MaskComposite`), then grown and blurred (`GrowMask`, `ImageBlur`) for a soft edge. For a mask alone, the run finds the painted area's bounding box when it stages the mask, and only that box plus some picture around it is cropped (`ImageCrop`, `CropMask`) and sampled (`InpaintPlan`: half the box's size of context on each side, at least 40% of the image's width and height). The whole canvas is sampled instead when that crop would cover 60% of it or more, for an outpaint, for a job with a ControlNet image, and when the request asks for it (`inpaintArea: "whole"`, the Studio's Inpaint area option). The sampled part is scaled to about the job's number of pixels in its own shape (`InpaintPlan::working_size`; `fit_job_to_inpaint` gives the empty latent and a custom scheduler that size). A `KSampler` graph then gets `InpaintModelConditioning` between its conditioning and the sampler (in the empty latent's place) and `DifferentialDiffusion` on its model; a `SamplerCustomAdvanced` graph gets `VAEEncode` → `SetLatentNoiseMask`. Last, the decode is scaled back and pasted onto the start image through the soft mask (`ImageCompositeMasked`) in the decode node's place, so pixels outside the mask are saved exactly as they were. A new arch needs nothing more than its `RecipeWiring`. The profile's `inpaint` flag says whether an arch takes it (`false` hides Inpaint in the Studio and the compiler refuses one); set it to `false` if a new arch's sampler is neither. A Blueprint whose `flowType` is `inpaint` always needs a start image with a mask or an outpaint.

ControlNet (`recipe/controlnet.rs`) is an arch fact, not a Blueprint flag: the profile's `controlnet` names the arch whose ControlNet models it runs and the way it runs them (`ControlNetMethod`; `None` = no ControlNet). A job that sends `values.controlnet` gets `LoadImage` → `ImageScale` (→ `Canny` for edges, or a `comfyui_controlnet_aux` preprocessor when it asks to make a depth map, pose or line art from a photo), then, again from `finish_recipe`: `ControlNetLoader` (→ `SetUnionControlNetType` for a catalog union model) → `ControlNetApplyAdvanced` between the conditioning and the `KSampler` (`ApplyAdvanced`, files in `controlnet`), or `ModelPatchLoader` → `ZImageFunControlnet` on the model the `KSampler` reads (`FunModelPatch`, Z-Image's Fun ControlNets, files in `model_patches`; added after the upscale tail, so Ultimate SD Upscale keeps the plain model). Set it only when ComfyUI core applies that arch's ControlNets one of these ways and its sampler is a `KSampler`, and add at least one of its ControlNets to the pinned catalog (`control_models/catalog.rs`, in its method's folder; a test fails otherwise).

A style reference (`recipe/style_reference.rs`) works the same way: the profile's `style_references` lists the ways the arch takes one, the default first (an IP-Adapter on the model; Flux Redux on the positive conditioning or USO's LoRA and `USOStyleReference` on the model; Krea 2's style LoRA on the model with the prompt re-encoded with the picture by `TextEncodeQwenImageEditPlus`). A request may pick one with `method`. `finish_recipe` adds it last, after the LoRAs and the upscale tail. Its files come from the same catalog.

Edit ("edit with words", `recipe/edit.rs`) rides on the Vary request too: a job whose `values.img2img` has `edit: true` makes a new picture from the start image as the prompt says. The profile's `edit` names how the arch does it (`None` = no Edit: the compiler refuses an edit job and the Studio offers no Edit mode). `EditMethod::ReferenceLatent` (Flux.2) follows Comfy-Org's `image_flux2` template: `LoadImage` → `ImageScaleToTotalPixels` (lanczos, 1 megapixel) → `VAEEncode` → `ReferenceLatent` on the sampler's positive conditioning, and `GetImageSize` of the scaled picture sizes the empty latent and the scheduler, so the image is sampled fresh from noise at the picture's shape (not a partial denoise). `finish_recipe` adds it last, after the upscale tail; a guider the tail shares is copied, so Ultimate SD Upscale refines tiles with the plain conditioning. `EditMethod::ReferenceMultiLatent` (FLUX 3) follows Comfy-Org's `image_flux3_klein_distilled_image_edit` template on a `KSampler` graph: `LoadImage` → `ReferenceMultiLatent` (`resolution` "resize", 1 megapixel, the arch's VAE) on the sampler's positive and negative conditioning, and the sampler starts from its `empty_latent` output (the picture's latent times zero) in place of the empty latent, which is dropped. `EditMethod::QwenImageEditPlus` (Qwen Image) follows Comfy-Org's `image_qwen_image_edit_2511` template on a `KSampler` graph: `LoadImage` → `FluxKontextImageScale`; the prompt and the negative are each re-encoded with the scaled picture (`TextEncodeQwenImageEditPlus`, the arch's VAE) → `FluxKontextMultiReferenceLatentMethod` ("index_timestep_zero"), a zeroed negative (CFG 1) zeroes the new prompt; the sampler starts from the scaled picture's `VAEEncode` at full denoise, with `CFGNorm` (1) on its model. `EditMethod::ReferenceMultiLatentSnapback` (Ideogram 4.6) follows Comfy-Org's `image_ideogram_4_6_image_edit` template on a guider graph: `LoadImage` → `ResizeImageMaskNode` ("stretch to multiple" 32, lanczos) → `ReferenceMultiLatent` (`resolution` "keep resolution", the arch's VAE, which must be wired or the picture is silently ignored; no negative under a `BasicGuider`) on the guider's conditioning; the sampler starts from its `empty_latent`, and `GetImageSize` of the stretched picture sizes the scheduler. `Ideogram46Snapback` (15 / 8 / 60, shade match on) takes the decode's place, against the picture as loaded: it scales the new image back to the picture's own size and puts back every pixel the edit didn't change, so Chat's keep untouched areas pass does not run on top (`EditMethod::restores_untouched`). The template ships its Resize node bypassed, but its notes say to stretch every picture to the 32-pixel grid and the snapback only scales back from that grid, so it is on. An arch whose edit needs a model trained for it sets `edit_needs_edit_flow` (Qwen Image: Qwen-Image-Edit 2511 edits, Qwen Image 2512 can't), so only its Blueprints whose `flowType` is `edit` edit, in the compiler and the Studio alike. An edit takes no mask, outpaint or ControlNet image. A Blueprint whose `flowType` is `edit` always needs a picture sent to edit.

Layout boxes (`recipe/layout.rs`) place labelled things where the user drew them. The profile's `layout` names how the arch reads them (`None` = no layout: the compiler refuses a job that sends one and the Studio offers no Layout button). `LayoutMethod::Flux3LayoutPrompt` (FLUX 3) follows Comfy-Org's FLUX 3 Image Klein templates: `CreateBoundingBoxes` (a canvas of the finished image's size, the boxes in its `editor_state` widget as pixel boxes whose description is the label, sent as `{"__value__": […]}` because ComfyUI reads a bare list as a link) → `elements` → `Flux3LayoutPrompt`, whose prompt (the user's, with the layout table after it) a new `CLIPTextEncode` encodes in the place of the plain one on the sampler's positive path (`graph::replace_prompt_encode`, which Krea 2's style reference uses too). `finish_recipe` adds it after the LoRAs and the upscale tail, so Ultimate SD Upscale refines tiles with the plain prompt, and before an edit, which reads the new conditioning. Box labels go through the prompt filter with the prompt.

---

## Checklist (do in this order)

1. Design the Comfy API graph and model **roles**.
2. Add a `RecipeArch` variant in `arch_id.rs` (serde + specta renames).
3. Add `backend/src/recipe/arch/<name>.rs` with `finish_recipe` (ControlNet + img2img + LoRA + upscale wiring).
4. Register the module in `arch/mod.rs` and the match arm in `recipe/mod.rs`.
5. Add the arch's row to `arch_defaults` in `defaults.rs` (size, steps, CFG or guidance, sampler/scheduler, USDU steps/denoise), taken from its official ComfyUI template.
6. Add the arch's row to `arch_profile` in `profile.rs`: label, slots (roles the compiler looks up, default URLs), capabilities, `lora_family` (itself, unless its LoRAs are another arch's), `controlnet`, `style_references`, `inpaint`, `edit` / `edit_needs_edit_flow` and `layout` (see above; start with none and `inpaint: true`), `prompt_target`, flags, and the `tuning` values its compiler reads (`tuned_text` / `tuned_number`, never a hard-coded fallback). `profile::tests` compiles a Blueprint built from the row.
7. Upscale / refine: `upscale_tail.rs` reads the defaults row; update `frontend/components/workspace/refine-controls.tsx` if needed.
8. Run **`bun run ipc:types`**: the new `RecipeArch` variant, `RECIPE_ARCHES`, `RECIPE_ARCH_DEFAULTS` and `RECIPE_ARCH_PROFILES` regenerate, and the Creator picks the arch up with no TypeScript edit.
9. Prompt Tools: a new dialect only if no existing `PromptTarget` fits.
10. Optional: an Official Blueprint (see section 4: it needs a `license`, and an `acceptance` on files the maker gates), plus its thumbnail; update the READMEs and tables.
11. Add compile tests in `recipe/tests.rs`; an official Blueprint is also checked by `recipe/shipped_tests.rs`.

**Minimum viable (generate works):** steps 2–6 + any user/official manifest with that `arch`.  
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
4. Call **`finish_recipe`** so ControlNet, img2img, LoRAs and the shared upscale tail rewire correctly.

```rust
finish_recipe(
    graph,
    values,
    manifest,
    ("1", 0),           // model source (UNET / checkpoint MODEL output)
    ("2", 0),           // clip source
    &[("7", "model")],  // nodes that consume MODEL (post-LoRA rewire)
    &[("4", "clip")],   // nodes that consume CLIP
    RecipeWiring {
        vae: ("3", 0),
        latent_id: "6",  // the empty latent: img2img encodes the start image here
        sampler_id: "8", // KSampler (gets `denoise`, ControlNet on its positive/negative) or SamplerCustomAdvanced (sigmas split)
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

The empty latent must have `width` / `height` inputs (img2img scales the start image to them, ControlNet the control image). On a custom-sampling path, img2img lengthens the scheduler feeding `SamplerCustomAdvanced.sigmas` to `steps / denoise` and keeps the low half of `SplitSigmasDenoise`, so the scheduler must take `steps`. `recipe/shipped_tests.rs` compiles every shipped Blueprint as img2img, and with a ControlNet when its arch takes one.

If the arch uses a **guider** path for Ultimate SD Upscale, use `UsduSampling::Guider` (see `flux2.rs` / `ideogram4.rs`). Point `scheduler_id` at the base scheduler node: the tail clones it at upscale steps and tile size and feeds USDU the low half of `SplitSigmasDenoise`, never the base schedule (that starts at pure noise). The scheduler must take `steps` / `width` / `height` inputs.

### Register

**`backend/src/recipe/arch/mod.rs`** - `mod` + `pub(crate) use`.

**`backend/src/recipe/mod.rs`** - match on `RecipeArch` (error string comes from `RecipeArch::supported_list()`).

### Stock defaults (one table)

**`backend/src/recipe/defaults.rs`** - `arch_defaults` is the only place an arch's stock settings live. Copy them from the arch's official template in [Comfy-Org/workflow_templates](https://github.com/Comfy-Org/workflow_templates).

- Compilers read steps / CFG / guidance / size through `steps_val`, `cfg_val`, `guidance_val` and `size_val` (live value, else the Blueprint's `defaults`, else the table). Don't hard-code fallbacks in a compiler.
- `synthetic_controls` (`controls.rs`) shows **Guidance** instead of CFG when the row has `guidance`.
- `sampler_name` / `scheduler_name` (`values.rs`) take the Studio's Sampler / Scheduler pick (`values.sampler` / `values.scheduler`), else the manifest's, else the row. Always call them with `values`, never read `manifest.sampler` in a compiler.
- `synthetic_controls` offers a **Scheduler** pick only when the profile's `named_scheduler` is true. An arch with its own scheduler node (Flux.2, Ideogram 4 and 4.6) sets it to `false`.
- It offers a **CFG** control only when the profile's `has_cfg` is true. An arch with no CFG at all (Ideogram 4.6, one pass per step through a `BasicGuider`) sets it to `false`, and the Creator shows no CFG field for it either.
- The upscale tail reads `usdu_steps`, `usdu_denoise` and `size` (tile edge) from the row.
- `bun run ipc:types` writes the table to `bindings.ts` as `RECIPE_ARCH_DEFAULTS`; the Creator (`frontend/lib/creator-arches.ts`) and `frontend/lib/host/upscale.ts` read it from there.

Only touch `frontend/lib/comfy-samplers.ts` if Comfy exposes a **new** sampler/scheduler name the UI must list.

### Profile (one table)

**`backend/src/recipe/profile.rs`** - `arch_profile` is the only place everything else about an arch lives. `recipe::compile` passes the row to the compiler.

| Field                                          | Used by                                                                                    |
| ---------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `label`, `hint`, `models_hint`                 | Pickers and the Creator                                                                    |
| `slots`                                        | Creator model rows; `role` must be what the compiler looks up                              |
| `capabilities`                                 | Written into new Blueprints                                                                |
| `lora_family`                                  | LoRA matching: archs with the same family share LoRAs (`loras_compatible`)                 |
| `controlnet`                                   | Whose ControlNet models it runs and how (`ControlNetMethod`); `None` hides ControlNet      |
| `style_references`                             | Style reference methods, default first; empty hides the style reference                    |
| `inpaint`                                      | `false` hides Inpaint and outpaint and makes the compiler refuse them                      |
| `edit`, `edit_needs_edit_flow`                 | How it edits from words (`EditMethod`), and whether only `flowType: edit` Blueprints can   |
| `layout`                                       | How it reads layout boxes (`LayoutMethod`); `None` hides the Layout button                 |
| `prompt_target`                                | Prompt Tools "Auto"                                                                        |
| `named_scheduler`, `clip_skip`, `v_prediction` | Studio Scheduler control; checkpoint graph nodes                                           |
| `has_cfg`                                      | Studio and Creator CFG control (`false`: the graph has no CFG)                             |
| `tuning`                                       | Arch settings (`clipType`, `auraShift`, …): compiler fallback, written into new Blueprints |
| `variants`                                     | A `defaults` entry that changes stock steps or drops guidance (Flux.1 Schnell)             |

### Regenerate IPC types

```bash
bun run ipc:types
```

This regenerates `bindings.ts` (and `RECIPE_ARCHES` from `RecipeArch::ALL`, `RECIPE_ARCH_DEFAULTS` from `arch_defaults`, `RECIPE_ARCH_PROFILES` from `arch_profile`).

---

## 3. Creator page (recipe form)

Creator Mode authors recipes without embedding Comfy. **`frontend/lib/creator-arches.ts`** builds `ARCHES` from `RECIPE_ARCH_PROFILES` and `RECIPE_ARCH_DEFAULTS`: one row per arch, plus one per variant (key `<arch>:<variant>`, e.g. `flux:schnell`). A new arch shows up after `bun run ipc:types` with no TypeScript edit; `creator-arches.test.ts` fails if a row is missing or differs from the Rust tables.

`creator-panel.tsx` only hosts the form - usually no change.

---

## 4. Official blueprint (optional)

Ship a package under `content/blueprints/<blueprint-id>/`:

```
manifest.json    # required - includes "arch": "your-arch"
thumbnail.png    # optional
```

Folders starting with `_` are ignored (e.g. `_example`). Resources are already bundled via `backend/tauri.conf.json`.

An Official manifest also needs what `cargo test` checks for every shipped Blueprint (all in [`content/blueprints/README.md`](../../content/blueprints/README.md)):

- a `license` (name, https link, `commercialUse`, one plain line of terms);
- an `acceptance` on every file whose maker gates it on Hugging Face (never `"gated": true`), checked in the maker's repo even when the file comes from a mirror;
- a `sha256` on every download, and Hugging Face links that name a commit (`bun scripts/pin-hashes.mjs` fills both in);
- optional smaller files for some GPUs under `alternatives`.

The safety checks apply to every Official Blueprint with nothing to set. Then update the supported-`arch` table and the "Packs today" table in `content/blueprints/README.md`, the Official Blueprints table in the root `README.md` (a Vitest check compares both with the manifests), the [architecture catalog](./architecture-catalog.md), and add a prompt to [`blueprint-thumbnail-prompts.md`](../blueprint-thumbnail-prompts.md).

---

## 5. LoRA support

LoRAs are a **shared library**, not blueprint `models[]`. Generate resolves the stack with `resolve_stack_for_generate(…, StackTarget::of(&manifest, source), …)` (an Official helper LoRA only on the Blueprints its `helperFor` names) and the compiler inserts `LoraLoader` nodes via `finish_recipe` / `finish_with_loras`.

A model loads a pack's variant for its own arch, else one of its LoRA family (`lora_family` in the profile; `variant_for_model` in Rust, `loraVariantFor` in TypeScript). Pony and Illustrious are in the SDXL family, so an `sdxl` LoRA runs on them. Stacked LoRAs with no variant for the family are left out of the generate, and the LoRA panel names them.

| Touchpoint                | Change                                                                                                                  |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Compiler                  | Call `finish_recipe` with correct model/clip consumers                                                                  |
| `profile.rs`              | `lora_family`: the arch itself, unless it loads another arch's LoRAs                                                    |
| `content/loras/README.md` | Document the new `arch`                                                                                                 |
| Helper / user packs       | Optional: `{ "arch": "your-arch", "filename", "path", "url" }` variant (plus `triggerWords` when that file has its own) |

Enable `capabilities.loras: true` on recipes that should show the LoRA stack.

---

## 6. Prompt Tools (Image to Prompt & Enhance)

The arch's dialect is `prompt_target` in its profile row; `PromptTarget::resolve` (`backend/src/prompt_tools/types.rs`) reads it, so there is no map to keep in sync. The panels keep the target on `auto` and send the active Image Blueprint's arch with each run, so the host picks the target; the "Auto" chip names the arch (`promptTargetOptions` in `frontend/lib/prompt-tools.ts`).

If the arch needs a **new dialect**, add a `PromptTarget` variant + `#[derive(Type)]`, dialect text in `prompts.rs`, UI labels in `PROMPT_TARGETS`, then `bun run ipc:types`. If it fits an existing dialect, only set `prompt_target` in its profile row.

---

## 7. Upscale / Refine

| File                                              | What                                                               |
| ------------------------------------------------- | ------------------------------------------------------------------ |
| `backend/src/recipe/defaults.rs`                  | `usdu_steps` / `usdu_denoise` / `size` (tile edge) in the arch row |
| `backend/src/recipe/upscale_tail.rs`              | USDU wiring; guider sigmas                                         |
| `frontend/lib/host/upscale.ts`                    | `defaultUsduSteps` / `defaultUsduDenoise` read the generated row   |
| `frontend/components/workspace/refine-derived.ts` | `turboArch` caution                                                |

---

## 8. Tests and docs

**`backend/src/recipe/tests.rs`** - add `compiles_<arch>_graph` (and USDU/guider cases if applicable).

**`backend/src/recipe/shipped_tests.rs`** compiles every `content/blueprints/*/manifest.json` as the Studio opens it, with a two-LoRA stack, and with each upscaler (SR, Ultimate SD Upscale, SUPIR, SeedVR2), and checks each graph with `graph_check.rs`: every link must point at an existing node and output of the right type, and every node must feed the `SaveImage`. It also fails when an arch has no shipped Blueprint. So once your arch has an official Blueprint it is covered. If the compiler emits a node class the check doesn't know, add its outputs and link inputs to `node_spec` in `graph_check.rs`.

Keep the README tables and the [architecture catalog](./architecture-catalog.md) in sync. No database migration - recipes and LoRA packs are files.

---

## Touchpoint index

| Area                    | Paths                                                                                                                 |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------- |
| Allowlist enum          | `backend/src/recipe/arch_id.rs` → `bun run ipc:types` → `frontend/lib/generated/bindings.ts` + `frontend/lib/arch.ts` |
| Arch profile            | `backend/src/recipe/profile.rs` → `RECIPE_ARCH_PROFILES` → `frontend/lib/creator-arches.ts` (`ARCHES`)                |
| Compiler                | `backend/src/recipe/arch/*`, `recipe/mod.rs`                                                                          |
| Finish / LoRA / upscale | `recipe/upscale_tail.rs`, `recipe/lora.rs`                                                                            |
| Controls / values       | `recipe/controls.rs`, `recipe/values.rs`                                                                              |
| Official recipes        | `content/blueprints/<id>/manifest.json`                                                                               |
| Helper LoRA packs       | `content/loras/<pack>/manifest.json` (`helperFor` names their Blueprints)                                             |
| Prompt Tools            | `frontend/lib/prompt-tools.ts`, `prompt_tools/types.rs`, `prompts.rs`                                                 |
| USDU defaults UI        | `frontend/lib/host/upscale.ts`, `frontend/components/workspace/refine-controls.tsx`                                   |
| IPC standards           | [`coding-standards.md`](./coding-standards.md)                                                                        |
| Tests                   | `backend/src/recipe/tests.rs`                                                                                         |

---

## End-to-end example: `z-image`

| Step            | Location                                         |
| --------------- | ------------------------------------------------ |
| Enum            | `RecipeArch::ZImage` (`"z-image"`)               |
| Compiler        | `arch/z_image.rs` → `finish_recipe`              |
| Dispatch        | `recipe/mod.rs` match                            |
| Profile         | unet / text_encoder / vae slots, `clipType` etc. |
| Official recipe | `content/blueprints/z-image-turbo/`              |
| LoRAs           | Variants with `"arch": "z-image"`                |
| Prompt Tools    | `prompt_target: ZImageKrea`                      |
| Upscale         | Denoise 0.15, steps cap 8                        |
| Tests           | `compiles_z_image_graph`                         |

**Secondary reference:** `flux` - DualCLIP, `usesGuidance: true`, PromptTarget `Flux`.  
**Checkpoint family:** `sdxl` / `sd15` share `compile_checkpoint`; `pony` is the same path plus `CLIPSetLastLayer` (−2) (`clip_skip` in its profile), and loads `sdxl` LoRAs (`lora_family: Sdxl`).

---

## Common pitfalls

- Adding a compiler without a `RecipeArch` variant → generate rejects the arch.
- Forgetting `bun run ipc:types` → Creator/LoRA pickers miss the id (`creator-arches.test.ts` fails).
- Profile slot roles that don’t match `model_by_role` → “recipe missing model” (`profile::tests` fails).
- Skipping `finish_recipe` → LoRAs and Refine never rewire.
- A `match` on `RecipeArch` or an arch string for a per-arch fact → it drifts from the profile; add a profile field instead.
- Guider arches wired as `UsduSampling::KSampler` (or a `scheduler_id` that is not the base scheduler) → USDU breaks.
- Hand-editing `frontend/lib/generated/bindings.ts` → overwritten on next export.
