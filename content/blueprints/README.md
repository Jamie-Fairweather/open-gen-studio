# Official Blueprints (built into the app)

The Blueprints that ship with the desktop app, and the manifest format every Blueprint uses. How Blueprints fit into the app: [How the app is built](../../docs/contributing/architecture.md#blueprints). The user-facing list (with licenses) is in the root [`README.md`](../../README.md#official-blueprints).

Adding a new `arch` (compiler + Creator + LoRAs + prompt tools): [`docs/contributing/adding-model-architectures.md`](../../docs/contributing/adding-model-architectures.md).

Shipped vs candidate arches: [`docs/contributing/architecture-catalog.md`](../../docs/contributing/architecture-catalog.md).

### Packs today

| Blueprint id           | `arch`           | Notes                                        |
| ---------------------- | ---------------- | -------------------------------------------- |
| `z-image-turbo`        | `z-image`        | Official turbo pack                          |
| `z-image-base`         | `z-image`        | Non-distilled base (quality / LoRA training) |
| `krea2-turbo`          | `krea2`          | Official turbo pack                          |
| `krea2-raw`            | `krea2`          | Undistilled RAW (train LoRAs here)           |
| `flux-dev`             | `flux`           | Flux.1 Dev                                   |
| `flux2-dev`            | `flux2`          | FP8 mixed, small-decoder VAE                 |
| `flux2-klein-4b`       | `flux2`          | Apache, 4-step, edits; Z-Image's TE, no LoRA |
| `flux3-image-klein`    | `flux3`          | 16-step, edits; own VAE name; US$5M cap      |
| `ideogram4`            | `ideogram4`      | Dual UNET                                    |
| `ideogram4-6`          | `ideogram4.6`    | One UNET, no CFG, 12 steps; US$1M cap        |
| `sdxl-base`            | `sdxl`           | RealVisXL V5.0 (photoreal, VAE built in)     |
| `animagine-xl-4`       | `sdxl`           | Anime, Danbooru tags, OpenRAIL++             |
| `pony-v6`              | `pony`           | Clip skip 2                                  |
| `qwen-image`           | `qwen-image`     | Qwen-Image-2512, text-in-image               |
| `qwen-image-2512-fast` | `qwen-image`     | 2512 + Lightning merged, 4-step, CFG 1       |
| `qwen-image-edit-2511` | `qwen-image`     | Edit only (`flowType` edit); 2512's TE + VAE |
| `chroma`               | `chroma`         | Chroma1-HD (fp8), real negatives             |
| `moss-image`           | `moss-image`     | Prompt Tools 9B's encoder, skip-layer CFG    |
| `ernie-image`          | `ernie-image`    | 20-step, real negatives; 24 GB, Flux.2 VAE   |
| `ernie-image-turbo`    | `ernie-image`    | 8-step, CFG 1; 24 GB, Flux.2 VAE             |
| `qwen-image-2-1`       | `qwen-image-2.1` | Research only (non-commercial license)       |

Retired: `qwen-image-distill`, `sd15`, `sd35-large`, `sd35-large-turbo`, `flux-schnell` and `noobai-vpred` (its license bans commercial use of the model and of its images; Animagine XL 4.0 replaced it). Their arches (and Flux.1's `fluxVariant: "schnell"`) still work for Blueprints made in the Creator (`illustrious` for users' own Illustrious and NoobAI v-pred checkpoints) and for the SD 1.5 ControlNets. The SD 3.5 ControlNets left the catalog with the SD 3.5 Blueprints, so `sd3.5` takes no ControlNet. Their downloads show in Settings → Storage as unused model files, except files another Blueprint still uses, and gallery images made with them keep their settings.

## Layout

```
content/blueprints/
  <blueprint-id>/
    manifest.json       # recipe: arch, models, defaults, capabilities
    thumbnail.png       # optional
```

No `workflow.api.json`. No `controls[]`. At generate time the app compiles a Comfy API graph from `arch` + live settings. User Mode controls are synthesized from the recipe (prompt / basic / core, etc.).

## `manifest.json` (recipe)

```json
{
  "id": "z-image-turbo",
  "name": "Z-Image Turbo",
  "category": "image",
  "description": "…",
  "license": {
    "name": "Apache-2.0",
    "url": "https://www.apache.org/licenses/LICENSE-2.0",
    "commercialUse": "yes",
    "terms": "Free for any use, including commercial."
  },
  "runtime": "comfyui",
  "minimumVramGb": 8,
  "flowType": "txt2img",
  "arch": "z-image",
  "sampler": "res_multistep",
  "scheduler": "simple",
  "capabilities": {
    "negative": false,
    "loras": false
  },
  "size": { "maxMegapixels": 2.36, "maxSide": 2048, "step": 16 },
  "defaults": {
    "width": 1024,
    "height": 1024,
    "steps": 8,
    "cfg": 1,
    "seed": 0
  },
  "models": [
    {
      "role": "unet",
      "filename": "model.safetensors",
      "path": "diffusion_models",
      "url": "https://huggingface.co/…/resolve/<commit>/model.safetensors",
      "sha256": "…64 hex digits…"
    }
  ],
  "customNodes": []
}
```

`category` is the media the Blueprint makes: `image`, `video` or `audio` (`MediaCategory`; any case, and a missing or unknown value reads as `image`). It picks the studio tab that lists the Blueprint and the gallery tab its outputs land on. Only `image` Blueprints can generate for now: the app refuses to run a `video` or `audio` one.

`flowType` is `txt2img` (the default), `img2img`, `inpaint` or `edit` (`RecipeFlow`). Every `txt2img` Blueprint can also start from an image (Vary in the Studio), and repaint only part of it (Inpaint and outpaint, with a painted mask or a grown canvas); an `img2img` one always needs a start image, and an `inpaint` one (an inpaint checkpoint, say) a start image with a mask or an outpaint. An `edit` one (Qwen Image Edit 2511) always needs a picture to edit from words, and does nothing else.

ControlNet needs no manifest field: a Blueprint takes a control image when its arch does (SD 1.5, SDXL, Pony, Illustrious, Flux.1, Qwen Image, Z-Image). An old `capabilities.controlnet` flag is ignored. A style reference is the same: SD 1.5, SDXL, Pony and Illustrious take one through IP-Adapter, Flux.1 through Flux Redux or USO, Krea 2 through its style reference LoRA.

Edit ("change a picture with words") needs no manifest field either: a `txt2img` Blueprint offers Edit when its arch can edit (Flux.2 and FLUX 3), and Qwen Image, whose way of editing needs a model trained for it, edits only with `flowType: "edit"` Blueprints. Layout boxes are the same: FLUX 3 Blueprints take them. See [What each arch can do](../../docs/contributing/architecture-catalog.md#what-each-arch-can-do).

### `license` (required, Official only)

Every Official Blueprint states its model's license, and `cargo test` (`every_shipped_blueprint_states_its_license`) checks it:

- `name`: the license's name, e.g. `Apache-2.0` or `Krea 2 Community License`.
- `url`: an https link to the license.
- `commercialUse`: `yes`, `no`, `revenueCap` (free only under a yearly revenue cap) or `unclear` (say why in `terms`).
- `terms`: the commercial terms in one plain line, e.g. "Free commercial use under US$1M revenue a year, after registering with Stability AI."

The Blueprint picker shows the name (a link to `url`) and `terms` on each card, plus a badge for anything but `yes` ("Non-commercial", "Revenue cap", "Check license"); first-run shows the badge. A license that asks for a notice in the app (Krea 2's) gets one in `MODEL_LICENSE_NOTICES` (`frontend/lib/legal.ts`), shown in Settings → About.

The other Official rows carry the same license with the same badge: each helper LoRA variant (`content/loras/README.md`, on its row in its Blueprint's LoRA panel), and the catalogs built into the app, in `backend/src/catalog_license.rs` constants: the upscalers (`upscale/catalog.rs`, shown under Refine's and Upscale's model picker), the ControlNet and style reference models and the Select by name model (`control_models/catalog.rs`, shown on their Download rows and under the picked model), the Prompt Tools models (`prompt_tools/models.rs`, on the install screen) and the image safety check's classifier (`safety/image_check.rs`, in Settings → About). A ControlNet catalog file whose maker gates it on Hugging Face has an `acceptance` there too, and downloads from the maker's repo: Flux Redux (`black-forest-labs/FLUX.1-Redux-dev`). Its install asks for a token and the license first, and the download job checks it before any file downloads, as for a Blueprint.

### `models[].acceptance` (Official only)

A model file whose license must be accepted on Hugging Face says so here. It replaces `"gated": true` in Official manifests (`cargo test` refuses `"gated"` there):

```json
"acceptance": {
  "hfPage": "https://huggingface.co/krea/Krea-2-Turbo",
  "checkRepo": "krea/Krea-2-Turbo",
  "checkRevision": "…full 40-character commit id…",
  "checkFile": "model_index.json"
}
```

- `hfPage`: the page the user accepts the license on (`https://huggingface.co/<checkRepo>`).
- `checkRepo`, `checkRevision`, `checkFile`: a small file in the maker's gated repo. The app asks for `https://huggingface.co/<checkRepo>/resolve/<checkRevision>/<checkFile>` with the user's token: 200 means accepted, 401/403 means not. `model_index.json` works for the diffusers-style repos (it is gated; `README.md` and `LICENSE.md` are not).

A Blueprint with any `acceptance` needs a Hugging Face token. Before it downloads, the install asks for a token if none is saved, sends the user to `hfPage` through the gated-model dialog, and checks acceptance (again on "I've accepted"). The download job's first step checks again, so no file downloads until the license was accepted.

**Get files from the maker's own repo when it publishes ComfyUI-loadable files** (then `checkRepo` is the repo the file comes from). When it doesn't, a mirror is fine (`Comfy-Org/…`), and `checkRepo` names the maker's repo, so the license is still accepted there first: Krea 2 (mirror `Comfy-Org/Krea-2`, accepted on `krea/Krea-2-Turbo` / `krea/Krea-2-Raw`), Flux.2 Dev (FP8 mirror, accepted on `black-forest-labs/FLUX.2-dev`) and Ideogram 4 (mirror, accepted on `ideogram-ai/ideogram-4-fp8`). Ideogram 4.6 downloads from Ideogram's own `ideogram-ai/Ideogram-4.6-dev-Comfy`, which has a gate of its own apart from the model card's `ideogram-ai/Ideogram-4.6-dev`, so it is accepted and checked there. `cargo test` (`files_under_a_license_to_accept_name_the_makers_repo`, `every_shipped_license_gate_is_well_formed`) checks these. `bun scripts/pin-hashes.mjs --refresh` does not move `checkRevision`.

Both fields are Official-manifest config: the Blueprint Creator has no field for them, and a Blueprint the user adds that copies them behaves exactly as if it didn't.

### `models[].alternatives` (optional, Official only)

A model can offer smaller copies of its file that some cards run well: int8 on NVIDIA RTX 20-series and newer, nvfp4 / fp4 "mixed" on RTX 50. The entry's own file (bf16 / fp8) stays the standard one, for AMD, Intel, older NVIDIA cards and the CPU:

```json
{
  "role": "unet",
  "filename": "z_image_turbo_bf16.safetensors",
  "path": "diffusion_models",
  "url": "https://huggingface.co/…/resolve/<commit>/…/z_image_turbo_bf16.safetensors",
  "sha256": "…",
  "alternatives": [
    {
      "filename": "z_image_turbo_int8_convrot.safetensors",
      "url": "https://huggingface.co/…/resolve/<commit>/…/z_image_turbo_int8_convrot.safetensors",
      "sha256": "…",
      "needs": "nvidiaRtx20"
    }
  ]
}
```

- `needs`: `nvidiaRtx20` (an NVIDIA card with compute capability 7.5 or newer: int8 doesn't run on the CPU and has open AMD bugs) or `nvidiaRtx50` (Blackwell, the only cards where nvfp4 pays off).
- An alternative goes in the entry's `path` under its role and license gate, with its own `filename`. A file other Blueprints share (Z-Image's `qwen_3_4b.safetensors`, which Flux.2 [klein] reads) keeps its one source: the smaller copy is a separate file next to it.

When the manifest is loaded, the app picks one file per model for this PC (`backend/src/blueprints/choice.rs`): the most demanding file the GPU ComfyUI runs on handles (the GPU vendor saved in Settings, else the one detected), then down to the standard file. A file already installed for the model wins over downloading another, so an update that adds alternatives never re-downloads an installed Blueprint. Settings → "Smaller model files for my GPU" (`smaller_model_files`, on by default) turns the alternatives off. Install, readiness, sizes, generate and Uninstall all see the picked file; Uninstall also removes an alternative an earlier pick downloaded. `bun scripts/pin-hashes.mjs` pins alternatives like any other file, and `cargo test` checks them with the rest (`a_shared_file_has_one_url_and_one_hash` included).

Shipped today: Z-Image Turbo and Base (int8 model, `qwen_3_4b_fp8_mixed` encoder; nvfp4 model for Turbo and `qwen_3_4b_fp4_mixed` encoder on RTX 50), Flux.2 Dev (`mistral_3_small_flux2_fp4_mixed` encoder on RTX 50), FLUX 3 Image Klein (int8 model and encoder; nvfp4 model on RTX 50), MOSS-Image (int8 model and the Prompt Tools 9B int8 encoder) and Qwen Image 2.1 (int8 model and encoder).

### Safety checks (every Official Blueprint)

Some Official models' licenses make the app filter what they make (Krea 2 Community License, Section 4.2). The host applies two light checks to every Official Blueprint, and never to a Blueprint the user adds (`backend/src/safety/`):

- **Prompt filter.** A prompt that pairs words about children with sexual words is refused when it is queued and again when it runs, after wildcards are expanded. A negative prompt that steers around it counts too: one that pushes adulthood away from a sexual prompt, or clothing away from a prompt about children. The word lists and their tests live in `safety/prompt_filter.rs`.
- **Image check.** When a job starts from a picture (Vary, inpaint, outpaint, style reference, ControlNet), each finished image is scored by [Falconsai/nsfw_image_detection](https://huggingface.co/Falconsai/nsfw_image_detection) (Apache-2.0, 343 MB, pinned commit and SHA-256) on the CPU before it is saved. An explicit one is never saved, ComfyUI's copy is deleted, and the job says it was blocked. Images made from a prompt alone are not checked. The classifier downloads with the first Official Blueprint install (as an extra step) or on first use.

A manifest needs nothing for these.

### `size` (the largest new picture)

Each model has a size it was trained at and a largest size where it still looks good. Past that you get doubled people, extra limbs or mush. `size` says where that limit is:

```json
"size": { "maxMegapixels": 2.0, "maxSide": 2048, "step": 16 }
```

- `maxMegapixels`: the largest width × height, in millions of pixels.
- `maxSide`: the longest width or height allowed, at any shape.
- `step`: the grid each side snaps to: `8`, `16`, `32` or `64` (the model's latent grid, or its training buckets: 64 for SDXL-based models, 32 for Qwen Image 2.1).

Image mode's size slider stops at the largest square that fits (√`maxMegapixels`, on the `step` grid), moves in `step`, and hides the quick picks above it; a wide or tall shape shrinks, keeping its shape, so it stays inside `maxSide`. Switching to a Blueprint, or "Reuse all settings" on a bigger picture, shrinks the size to fit and says so. In Chat, "max", "largest" or "4K" is made at most at these caps, and the reply says the real size and offers Upscale. A size over about 4.2 megapixels (FLUX 3 Image Klein's 4K, Qwen Image 2.1's top end) is the user's choice: Chat asks whether to make it natively (slow) or at half the size and then upscale it to exactly the size asked for (a 4× upscaler overshoots, and the result is scaled back down to it). The `width` and `height` controls keep ComfyUI's whole range (64–16384), so Upscale, Inpaint and outpaint, Vary and Edit still work on a picture bigger than the caps: the caps are about the size of a new picture only.

Every key is optional. A missing key, or a bad one (zero, negative, the wrong type, a `step` not in the list), takes the arch's value from `size_caps` in [`backend/src/recipe/defaults.rs`](../../backend/src/recipe/defaults.rs) (`manifest_size_caps`); a bad value never stops the Blueprint loading. Where an arch has two Official Blueprints with different limits, the arch's value is the safer one (Krea 2 RAW's 1024 for `krea2`, Z-Image Turbo's 2.36 MP for `z-image`). SD 1.5, SD 3.5 and an unknown arch keep the old 4096 × 4096 range until they are looked up.

Every Official manifest sets all three keys, from the maker's own pages (model card, README, paper, hosted API or ComfyUI docs): when the maker gives both a "supported" and a lower "recommended" size, the recommended one; when the maker gives none, the trained size or the edge of the maker's recommended sizes. `cargo test` checks each one's default size and the maker's largest listed size fit (`every_shipped_blueprint_sets_size_caps_its_default_fits`, `the_makers_largest_size_fits_each_official_blueprint`). The numbers and their sources are in issue #468.

`size` is not Official-only: a Blueprint the user adds keeps its own, and gets its arch's without one. The Blueprint Creator has no field for it (it is left out of the Creator's IPC type), but a Creator save keeps a hand-added `size`.

### `sha256` (required for every download)

Each model with a `url` pins the SHA-256 of the file it downloads. The app checks the download against it before the file counts as installed; a file that doesn't match is deleted and the install fails with a clear message. After adding or changing a URL, run `bun scripts/pin-hashes.mjs` to fill the hashes in (it reads them from Hugging Face / Civitai / GitHub metadata, so big files are not downloaded). `bun scripts/pin-hashes.mjs --check` compares every pin with upstream.

**Hugging Face links name a commit.** A `resolve/main` link serves whatever was uploaded last, so one re-upload upstream would fail the hash check on every install. Official links use `resolve/<commit>` instead (the full 40-character commit id the `sha256` was read from); the script rewrites a `resolve/main` link to it, and to the repo's current name if it was renamed. To move to a newer upload, run `bun scripts/pin-hashes.mjs --refresh`, which takes each repo's latest commit and its hashes. `cargo test` (`every_shipped_hugging_face_download_names_a_commit`) checks this.

**Shared files have one source.** Blueprints that save the same `path/filename` (e.g. `vae/ae.safetensors`) share one file on disk, so they must use the same `url` and `sha256`. `cargo test` (`a_shared_file_has_one_url_and_one_hash`) and the script both check this.

### Supported `arch` (v1)

| `arch`           | Loaders                                                                                                                                                       | Negative                                    |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| `z-image`        | UNET + text encoder + VAE (+ AuraFlow)                                                                                                                        | when `capabilities.negative` and CFG &gt; 1 |
| `krea2`          | UNET + text encoder (`CLIPLoader` type `krea2`) + VAE + EmptyLatentImage                                                                                      | no                                          |
| `flux`           | UNET + DualCLIP (`t5` + `clip_l`) + VAE (+ FluxGuidance / ModelSamplingFlux; neither with `fluxVariant: "schnell"`)                                           | no (use Guidance)                           |
| `flux2`          | UNET + CLIP (`clip`) + VAE (+ FluxGuidance / EmptyFlux2LatentImage / Flux2Scheduler; CFGGuider at CFG 1 instead of FluxGuidance with `flux2Variant: "klein"`) | no (use Guidance)                           |
| `flux3`          | UNET + text encoder (`CLIPLoader` type `flux3`) + VAE + EmptyFlux2LatentImage + KSampler                                                                      | when `capabilities.negative` and CFG &gt; 1 |
| `ideogram4`      | Dual UNET (`unet` + `unet_uncond`) + CLIP (`ideogram4`) + VAE (+ CFGOverride / DualModelGuider / Ideogram4Scheduler)                                          | no                                          |
| `ideogram4.6`    | UNET + CLIP (`ideogram4`) + VAE + BasicGuider (no CFG) + EmptyFlux2LatentImage + Ideogram4Scheduler (mu / std / alpha)                                        | no                                          |
| `sdxl` / `sd15`  | Checkpoint (+ optional VAE)                                                                                                                                   | when `capabilities.negative` and CFG &gt; 1 |
| `pony`           | Checkpoint (+ optional VAE) + `CLIPSetLastLayer` (−2)                                                                                                         | when `capabilities.negative` and CFG &gt; 1 |
| `illustrious`    | Checkpoint + clip skip (−2) + `ModelSamplingDiscrete` (v_prediction / zsnr)                                                                                   | when `capabilities.negative` and CFG &gt; 1 |
| `qwen-image`     | UNET + CLIP (`qwen_image`) + VAE + EmptySD3Latent + AuraFlow                                                                                                  | when `capabilities.negative` and CFG &gt; 1 |
| `sd3.5`          | Checkpoint + TripleCLIP (`clip_l` / `clip_g` / `t5`) + EmptySD3Latent + ModelSamplingSD3                                                                      | when `capabilities.negative` and CFG &gt; 1 |
| `chroma`         | UNET + CLIP (`chroma`) + `T5TokenizerOptions` (0, 0) + Flux VAE + EmptySD3Latent + AuraFlow                                                                   | when `capabilities.negative` and CFG &gt; 1 |
| `moss-image`     | UNET + `SkipLayerGuidanceDiTSimple` + CLIP (`moss_image`) + VAE + EmptyFlux2LatentImage + KSampler                                                            | when `capabilities.negative` and CFG &gt; 1 |
| `ernie-image`    | UNET + CLIP (`flux2`) + Flux.2 VAE + EmptyFlux2LatentImage + KSampler                                                                                         | when `capabilities.negative` and CFG &gt; 1 |
| `qwen-image-2.1` | UNET + `QwenImage21Cache` + CLIP (`qwen_image`) + `TextEncodeQwenImage21` + VAE + EmptyLatentImage + KSampler                                                 | when `capabilities.negative` and CFG &gt; 1 |

### Model `role`

Every model needs the `role` its arch expects. Roles are matched exactly: a missing or misspelled role is an error ("recipe missing model with role …"), never a guess from the folder.

| Role            | Typical `path`                     |
| --------------- | ---------------------------------- |
| `unet`          | `diffusion_models`                 |
| `unet_uncond`   | `diffusion_models` (Ideogram 4)    |
| `text_encoder`  | `text_encoders`                    |
| `t5` / `clip_l` | `text_encoders` (Flux.1 DualCLIP)  |
| `clip`          | `text_encoders` (Flux.2 single TE) |
| `vae`           | `vae`                              |
| `checkpoint`    | `checkpoints`                      |

### `customNodes[]` (optional, Official only)

Prefer arches that need **no** custom nodes. When one is needed, pin it like the app's own managed nodes (`backend/src/pins.rs`): never a branch tip.

```json
"customNodes": [
  {
    "name": "ComfyUI-Example",
    "repo": "https://github.com/someone/ComfyUI-Example.git",
    "commit": "…full 40-digit commit SHA…"
  }
]
```

On install the repo is cloned into portable `ComfyUI/custom_nodes/<name>` and checked out at exactly `commit`. `name` is one plain folder name (no `/`, `\`, `..` or `:`), `repo` must be `https://`, and `commit` a full SHA; `cargo test` (`every_shipped_custom_node_is_pinned_to_a_commit`) checks all three. A folder of that name the app did not install is never replaced.

Only Official Blueprints may list custom nodes: a custom node is Python that ComfyUI runs at its next start. A Blueprint the user adds (Creator Mode or a folder dropped into the user Blueprints folder) that lists any is refused at install, with a message saying to install the nodes by hand.

### Seed

Default `0` = random each generate.

### Negative prompt

`defaults.negative` (optional) is the text the Negative prompt box starts with when the Blueprint is picked; the user can edit or clear it, and the box's text is what is sent. Qwen Image 2512 and Animagine XL 4.0 use their model cards'. It only matters with `capabilities.negative`, and the graph only encodes it when CFG &gt; 1.

### Defaults the manifest leaves out

`sampler`, `scheduler`, `steps`, `cfg`, `guidance`, `width` and `height` fall back to the arch's stock settings in [`backend/src/recipe/defaults.rs`](../../backend/src/recipe/defaults.rs), which follow the official ComfyUI templates. The frontend reads the same table from the generated bindings (`RECIPE_ARCH_DEFAULTS`).

A Flux.1 Schnell Blueprint (no Official one ships; FLUX.2 [klein] 4B replaced it, but users can make one in the Creator) sets `"fluxVariant": "schnell"` in `defaults`: it has no guidance input and samples at its own shift, so the graph has no `FluxGuidance` or `ModelSamplingFlux` and the Studio shows no Guidance control.

Flux.2 [klein] 4B sets `"flux2Variant": "klein"`: it has no guidance input either, so the graph samples through a `CFGGuider` at CFG 1 (against the zeroed prompt) in place of `FluxGuidance` and `BasicGuider`, in 4 steps, and the Studio shows no Guidance control. It reads Z-Image's Qwen 3 4B text encoder (same file, same URL and hash) with the full Flux.2 VAE Ideogram 4 also uses, so with Z-Image installed it downloads only its own 4 GB model and the 0.34 GB VAE. Flux.2 Dev's LoRAs don't fit it, so it sets `capabilities.loras: false`.

FLUX 3 Image Klein downloads from Black Forest Labs' [flux-3-image-klein-comfy](https://huggingface.co/black-forest-labs/flux-3-image-klein-comfy) repo, which is gated with automatic approval: every file has an `acceptance` (checked on its `NOTICE.md`), so the install asks for a Hugging Face token and the license once, with no wait. It samples as the official `image_flux3_klein_distilled_t2i` template does (KSampler 16 steps, CFG 1, euler / simple, `EmptyFlux2LatentImage`), without the template's prompt upsampler (Prompt Tools does that), and edits with `ReferenceMultiLatent` like `image_flux3_klein_distilled_image_edit`. The standard files are bf16 (11.1 GB model, 8.9 GB text encoder); NVIDIA RTX 20-series and newer get the template's int8 model and encoder (about 11 GB in all with the VAE), RTX 50 the nvfp4 model. Upstream names its VAE `vae/flux2-vae.safetensors`, but those bytes are not the Flux.2 VAE Flux.2 [klein] and Ideogram 4 save under that name, so it is saved as `flux3-vae.safetensors` (and its bf16 encoder, whose upstream name Krea 2's different bf16 file also has, as `qwen3vl_4b_flux3_bf16.safetensors`); a Creator FLUX 3 Blueprint gets the same names from the profile's `defaultFilename`.

MOSS-Image downloads Comfy-Org's [MOSS-Image](https://huggingface.co/Comfy-Org/MOSS-Image) repackage of OpenMOSS's SFT model and samples as the official `image_moss_image_t2i` template does: KSampler 25 steps, CFG 2.5, er_sde / simple, from `EmptyFlux2LatentImage`, with `SkipLayerGuidanceDiTSimple` (single layer "22", the first half of the schedule) thinning the negative pass, and the template's negative. The template's prompt rewriter and layout nodes are left off (Prompt Tools does that job). Its text encoder is Qwen3.5 9B from Comfy-Org/Qwen3.5 at the commit Prompt Tools pins: NVIDIA RTX 20-series and newer get the int8 file, the very file (link and hash) the Prompt Tools 9B downloads, so with Prompt Tools installed there is no second 9.75 GB download and Uninstall keeps it while either needs it; other cards get bf16. The VAE is the template's small-decoder `flux2-vae_small.safetensors` (not Black Forest Labs' small-decoder file, which has other bytes).

ERNIE-Image and ERNIE-Image Turbo download Comfy-Org's [ERNIE-Image](https://huggingface.co/Comfy-Org/ERNIE-Image) files (bf16 only, 16 GB each, with the 7.7 GB Ministral 3 3B encoder) and read the Flux.2 VAE Flux.2 [klein] and Ideogram 4 use (same link and hash; ERNIE's own copy has the same bytes). They sample as the `image_ernie_image` and `image_ernie_image_turbo` templates do: base 20 steps at CFG 4 with an encoded negative (the card says 50 steps), Turbo 8 steps at CFG 1 against the zeroed prompt. The model card asks for 24 GB of VRAM, so both set `minimumVramGb: 24`. The prompt enhancer is left off.

Ideogram 4.6 downloads its int8 model from Ideogram's [Ideogram-4.6-dev-Comfy](https://huggingface.co/ideogram-ai/Ideogram-4.6-dev-Comfy) repo, which is gated with automatic approval (the install asks for a Hugging Face token and the license once, with no wait), and samples as the official `image_ideogram_4_6_text_to_image` template does: one diffusion model and no CFG (the prompt into a `BasicGuider`, so the Studio shows no CFG control), `EmptyFlux2LatentImage`, `Ideogram4Scheduler` at 12 steps with the 4.6 numbers (mu 1.25, std 2.25, alpha 0.25) and euler, at the template's 2 megapixels (1440 × 1440). Its int8 Qwen3-VL 8B encoder is the very file (link and hash) Qwen Image 2.1 picks on NVIDIA cards, and its VAE is Ideogram 4's Flux.2 VAE, as the template loads (Ideogram's repo ships FLUX 3's VAE bytes under that name). The template's Magic Prompt is left off: Prompt Tools' Enhance rewrites prompts, and Magic Prompt makes the same seed give a different picture. It edits pictures from words like the `image_ideogram_4_6_image_edit` template (the same Blueprint, any `flowType`): the picture stretched to the 32-pixel grid goes into `ReferenceMultiLatent` at its own size, and `Ideogram46Snapback` scales the edit back to the picture's size and puts back what didn't change, so Chat skips its own keep untouched areas pass for it. Its license (Ideogram Non-Commercial Model Agreement) allows commercial use while yearly revenue is under US$1M, never as an API or hosted service of the model, so it is `revenueCap`. Ideogram 4 stays alongside it. `minimumVramGb` 16 is provisional until it is checked on a 16 GB card.

Qwen Image 2.1 is for research and non-commercial use only (Qwen Research License), and its name, description and license badge say so. It downloads Comfy-Org's [Qwen-Image-2.1](https://huggingface.co/Comfy-Org/Qwen-Image-2.1) repackage and samples as the `image_qwen_image_2_1_t2i` template does: `QwenImage21Cache` (auto, default) on the model, `TextEncodeQwenImage21` (prompt and negative in one node) with the Qwen3-VL 8B encoder, `EmptyLatentImage`, KSampler 25 steps, CFG 1, euler / simple, and its own 64-channel VAE, which decodes RGBA. RTX 20-series and newer get the template's int8 model and encoder, other cards bf16. The prompt rewriters (Qwen3.5 PE models) are left out: they are non-commercial too. Turbo is not shipped yet: its template samples a fixed 8-step `ManualSigmas` schedule, which the shared Vary, inpaint and Ultimate SD Upscale code can't split.

Qwen Image 2512 Fast downloads [lightx2v/Qwen-Image-2512-Lightning](https://huggingface.co/lightx2v/Qwen-Image-2512-Lightning)'s merged file (`qwen_image_2512_fp8_e4m3fn_scaled_comfyui_4steps_v1.0.safetensors`, Qwen-Image-2512 with the 4-step Lightning LoRA baked in): a Blueprint can't bundle a LoRA (no model `role` loads one), so the merged file is the only way without code. It samples as Lightning's ComfyUI workflow does: 4 steps, CFG 1, euler / simple, AuraFlow shift 3. At CFG 1 a negative does nothing, so it sets `capabilities.negative: false`. It shares Qwen Image 2512's text encoder and VAE (same files, URLs and hashes).

Animagine XL 4.0 downloads [cagliostrolab/animagine-xl-4.0](https://huggingface.co/cagliostrolab/animagine-xl-4.0)'s Opt file (`animagine-xl-4.0-opt.safetensors`, VAE built in) and runs as a plain `sdxl` checkpoint with the card's settings: Euler a (`euler_ancestral` / `normal`), CFG 5, 28 steps, 1024x1024, no clip skip, and the card's negative. It was trained on Danbooru-style tags (`1girl, character, series, rating, ..., masterpiece, high score, great score, absurdres`); Prompt Tools already writes tag-style prompts for `sdxl`.

## Tips

- Keep ids stable (`z-image-turbo`)
- Folder names starting with `_` are ignored (e.g. `_example`)
- **Creator Mode** uses the recipe form (arch + models) - no Comfy capture required
