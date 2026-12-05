# Architecture catalog

Checklist of ComfyUI graph families worth supporting as a `RecipeArch`, vs what Open Gen Studio already ships.

**Source of truth for shipped ids:** `RecipeArch` in [`backend/src/recipe/arch_id.rs`](../../backend/src/recipe/arch_id.rs) → `bun run ipc:types` → `RECIPE_ARCHES`.

**How to add one:** [`adding-model-architectures.md`](./adding-model-architectures.md).

**Scope:** `flowType: txt2img`, plus img2img (Vary) and inpaint / outpaint (a Vary with a painted mask or a grown canvas), which every arch runs from the same recipe, and ControlNet on the archs whose profile names a ControlNet family (SD 1.5, SDXL and its finetunes, SD 3.5, Flux.1, Qwen Image, and Z-Image through its Fun ControlNet model patch), and a style reference on the archs whose profile names one (IP-Adapter on SD 1.5 and SDXL, Flux Redux or USO on Flux.1, the style reference LoRA on Krea 2). Edit and video need a new flow type, not just an arch id.

Legend: ✅ supported · ☐ candidate · — covered by an existing arch (no separate id) · ⏸ blocked on new flow type

---

## Supported today

|     | `arch` id        | Compiler / notes                                                            | Official blueprint                                           |
| --- | ---------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------ |
| ✅  | `z-image`        | `arch/z_image.rs`                                                           | `z-image-turbo`, `z-image-base`                              |
| ✅  | `krea2`          | `arch/krea2.rs`                                                             | `krea2-turbo`, `krea2-raw`                                   |
| ✅  | `flux`           | `arch/flux.rs` (DualCLIP, guidance; Schnell variant: no guidance)           | `flux-dev`                                                   |
| ✅  | `flux2`          | `arch/flux2.rs` (custom sampling / guider USDU; klein variant: CFGGuider 1) | `flux2-dev`, `flux2-klein-4b`                                |
| ✅  | `flux3`          | `arch/flux3.rs` (KSampler; edit: ReferenceMultiLatent)                      | `flux3-image-klein`                                          |
| ✅  | `ideogram4`      | `arch/ideogram4.rs`                                                         | `ideogram4`                                                  |
| ✅  | `sdxl`           | shared `arch/checkpoint.rs`                                                 | `sdxl-base`, `animagine-xl-4`                                |
| ✅  | `sd15`           | shared `arch/checkpoint.rs`                                                 | none (user checkpoints, ControlNets)                         |
| ✅  | `pony`           | `checkpoint.rs` + `CLIPSetLastLayer` (−2)                                   | `pony-v6`                                                    |
| ✅  | `qwen-image`     | `arch/qwen_image.rs` (AuraFlow + EmptySD3; edit: QwenImageEditPlus)         | `qwen-image`, `qwen-image-2512-fast`, `qwen-image-edit-2511` |
| ✅  | `illustrious`    | `checkpoint.rs` + clip skip + `ModelSamplingDiscrete` (v-pred)              | none (user checkpoints)                                      |
| ✅  | `sd3.5`          | `arch/sd35.rs` (TripleCLIP + ModelSamplingSD3)                              | none (user checkpoints, ControlNets)                         |
| ✅  | `chroma`         | `arch/chroma.rs` (CLIP type chroma + AuraFlow)                              | `chroma`                                                     |
| ✅  | `moss-image`     | `arch/moss_image.rs` (KSampler + SkipLayerGuidanceDiTSimple)                | `moss-image`                                                 |
| ✅  | `ernie-image`    | `arch/ernie_image.rs` (KSampler, CLIP type flux2, Flux.2 VAE)               | `ernie-image`, `ernie-image-turbo`                           |
| ✅  | `qwen-image-2.1` | `arch/qwen_image21.rs` (QwenImage21Cache + TextEncodeQwenImage21)           | `qwen-image-2-1` (research only)                             |

`sd15`, `sd3.5`, `illustrious` and Flux.1's Schnell variant (`fluxVariant: "schnell"`) no longer have an Official Blueprint (Stability has nothing newer coming; FLUX.2 [klein] 4B replaced Schnell; NoobAI's license bans commercial use of its images, so Animagine XL 4.0 on `sdxl` replaced it), but they stay supported: the SD 1.5 and SD 3.5 ControlNets and the SD 1.5 IP-Adapter need them, and so do Blueprints users make in the Creator (users' own Illustrious and NoobAI v-pred checkpoints run on `illustrious`). The Rust graph tests cover them through user-made test Blueprints in `backend/src/recipe/test_blueprints/`.

---

## Later / heavier (txt2img)

|     | Proposed `arch`        | Why hold                                                                  |
| --- | ---------------------- | ------------------------------------------------------------------------- |
| ☐   | `hidream` (HiDream-I1) | Strong adherence, MIT — four text encoders, heavy VRAM                    |
| ☐   | `hunyuan-image`        | Native Comfy examples; less consumer mindshare than Qwen / Flux / Z-Image |
| ☐   | `hidream-o1`           | Newer unified model; still early                                          |

---

## Covered without a new arch

Use an existing id; do not invent a duplicate `RecipeArch`.

| Model family                                | Use                                              |
| ------------------------------------------- | ------------------------------------------------ |
| Juggernaut / RealVis / most SDXL fine-tunes | `sdxl`                                           |
| Illustrious **EPS** (epsilon-pred)          | `sdxl` (or `pony` if clip skip 2 is enough)      |
| Illustrious / NoobAI **v-pred**             | `illustrious`                                    |
| Pony fine-tunes                             | `pony`                                           |
| Flux.2 [klein] (different TE, same family)  | `flux2` with `flux2Variant: "klein"`             |
| AuraFlow / Lumina 2                         | Overlap with `z-image` / `flux` for this product |

`illustrious` always forces v-prediction, so Creator labels it **Illustrious (v-pred)** and tells users to pick **SDXL** for a regular (eps) Illustrious checkpoint. An eps checkpoint run as `illustrious` comes out washed out or blown out.

Arch aliases (`sd3` for `sd3.5`, see `RecipeArch::parse`) still load, but every Blueprint read hands the app the canonical id, so the Creator form and labels never see the alias.

---

## Needs a new flow type (not just an arch)

|     | Capability      | Notes                                                         |
| --- | --------------- | ------------------------------------------------------------- |
| ⏸   | Qwen-Image-Edit | Instruction / multi-image edit — needs edit / img2img flow    |
| ⏸   | Flux Kontext    | Character-consistent editing — same                           |
| ⏸   | Wan 2.1         | Dominant local **video** (1.3B ~8GB); new video pipeline + UI |
| ⏸   | Hunyuan Video   | Quality leader for local video; heavier than Wan              |

---

## Explicitly deprioritized

Niche or declining for a consumer recipe app — skip unless demand is clear.

- Stable Cascade
- PixArt Alpha / Sigma
- OmniGen 2
- Standalone AuraFlow (unless product wants it named)
- Older HunyuanDiT image (superseded by newer families)

---

## Suggested next product work

1. Edit flows (Qwen Edit / Kontext) before more niche txt2img arches
2. `wan` when video is an intentional product surface
3. Heavier txt2img candidates (`hidream`, `hunyuan-image`) only if demand is clear

Update this file when adding or retiring a `RecipeArch`. Keep the “Supported today” table aligned with `RecipeArch::ALL`.
