# Open Gen Studio: models and Blueprints audit

**Date:** 2026-12-04
**Scope:** every shipped Blueprint in `content/blueprints/`, the LoRA packs in `content/loras/`, the upscalers and ControlNets in the catalog, and the open image models released since we picked ours.
**How it was checked:** every repo, file name, size and hash below was checked against the Hugging Face API, the model cards, the ComfyUI release notes, the official ComfyUI workflow templates and the Civitai API. Anything we could not check is marked **(unverified)**.

> **Words used in this report.**
> _Blueprint_: one model setup the app can download and run.
> _Gated_: Hugging Face makes you log in and accept terms before it lets you download.
> _bf16 / fp8 / int8 / nvfp4_: ways of storing the model's numbers. bf16 is full size. fp8 and int8 are about half that. nvfp4 is about a quarter, but it is only fast on RTX 50-series ("Blackwell") cards.
> _int8_convrot_: ComfyUI's own int8 format. It works on NVIDIA cards from RTX 20-series up. It does not run on the CPU, and AMD and Intel support is unknown.
> _Text encoder_: the part that reads your prompt. _VAE_: the part that turns the model's output into pixels.
> _LoRA_: a small add-on file that nudges a model toward a style or skill.
> _Distilled / Turbo_: a version trained to need far fewer steps, so it is faster.
> _AA Elo_: the score on the [Artificial Analysis](https://artificialanalysis.ai) leaderboards, where people vote between two pictures. Higher is better. The text-to-image board and the editing board are separate, so their numbers can't be compared with each other.
> _Core_: built into ComfyUI itself, with no extra custom nodes needed.

---

## 1. The short version

- **Two quick fixes first.** The Flux.1 Schnell download now needs a login. Our pinned BFL link returns "401 Unauthorised". [Comfy-Org/Flux-1-Schnell](https://huggingface.co/Comfy-Org/Flux-1-Schnell) has the exact same file with no login. Flux.1 Dev has the same fix: [Comfy-Org/Flux-1-Dev](https://huggingface.co/Comfy-Org/Flux-1-Dev) has a byte-identical copy. Separately, Ideogram 4 uses the wrong `mu` setting (0.5). The official default is 0.0.
- **Update three Blueprints to better files.** Qwen Image becomes **Qwen-Image-2512**: same repo, same commit, same helper files, only the main file changes. Chroma becomes **Chroma1-HD**, because the old Chroma repo is marked deprecated. SDXL Base becomes **RealVisXL V5.0**, which runs on our existing SDXL setup.
- **Retire five Blueprints.** Qwen Image Distill, SD 1.5, SD 3.5 Large and SD 3.5 Large Turbo are old, and better options already exist. NoobAI's license bans commercial use of both the model and its images, so replace it with Anima or an openly licensed SDXL anime model. If we keep NoobAI instead, label it clearly.
- **Add three new models.** **FLUX.2 [klein] 4B** (fast, Apache-2.0, runs on 12 GB cards). **FLUX 3 Image Klein** (top-tier quality at 5.6B, runs from 8 GB, needs the ComfyUI upgrade, and is free for commercial use only under US$5M revenue). **Anima** (the most popular new anime model, very low effort, but the model itself is non-commercial).
- **Start "edit with words" on the cheap.** Add an Edit mode to the Flux.2 Dev Blueprint we already ship. It needs no new downloads. Then add FLUX.2 [klein] 4B Edit as the default editor and Qwen-Image-Edit-2511 as the high-quality one.
- **Upgrade ComfyUI from v0.28 to v0.47.** Most of the new models need it: FLUX 3 Klein (v0.41), Qwen-Image 2.1 (v0.37), MOSS (v0.42) and Anima's control add-ons (v0.29).
- **Show the license in the app.** No manifest has a license field today. Nine of our 17 Blueprints have non-commercial or revenue-capped terms that users can't see.
- **Upscaling: use SeedVR2 for "restore", and move SUPIR into core.** Both are now built into ComfyUI. We can drop the SUPIR custom node.

---

## 2. Every shipped Blueprint

| Blueprint                       | Verdict                      | Why (one line)                                                                                                                      | New files / repos if changing                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `flux-dev` (Flux.1 Dev)         | **Update** (link only)       | Our pin comes from the gated BFL repo; an ungated mirror has the identical file                                                     | [Comfy-Org/Flux-1-Dev](https://huggingface.co/Comfy-Org/Flux-1-Dev) `flux1-dev.safetensors` (sha `4610115b…`, 23.80 GB). Drop `gated: true`. Settings stay: 20 steps, cfg 1, euler/simple                                                                                                                                                                                                                               |
| `flux-schnell` (Flux.1 Schnell) | **Update now**, retire later | Pinned BFL link returns 401 and the manifest has no `gated` flag, so downloads fail                                                 | [Comfy-Org/Flux-1-Schnell](https://huggingface.co/Comfy-Org/Flux-1-Schnell) at `d31e0406…`, same sha `9403429e…`, Apache-2.0. Once klein 4B ships, Schnell can go                                                                                                                                                                                                                                                       |
| `flux2-dev` (Flux.2 Dev)        | **Keep** (small tweak)       | Pin `9630c1b4` is still the newest commit                                                                                           | Optional: swap the VAE for `full_encoder_small_decoder.safetensors` (0.25 GB, Apache-2.0). It decodes about 1.4x faster with about 1.4x less VRAM and "almost identical" output. See section 3                                                                                                                                                                                                                          |
| `krea2-raw`                     | **Keep**                     | Pin `588feaf9` is the latest; settings match the [krea-ai/krea-2](https://huggingface.co/krea-ai/krea-2) README (52 steps, cfg 3.5) | None. Add a license label (section 7)                                                                                                                                                                                                                                                                                                                                                                                   |
| `krea2-turbo`                   | **Keep**                     | Same pin; README says 8 steps with CFG off                                                                                          | None. Add a license label                                                                                                                                                                                                                                                                                                                                                                                               |
| `chroma` (Chroma Unlocked v50)  | **Replace**                  | [lodestones/Chroma](https://huggingface.co/lodestones/Chroma) says "THIS REPO IS DEPRECATED!"                                       | [Comfy-Org/Chroma1-HD](https://huggingface.co/Comfy-Org/Chroma1-HD) at `595f6c41`: `Chroma1-HD-fp8mixed.safetensors` (9.19 GB, sha `a2928ca6…`) or bf16 (17.80 GB, `d446d969…`). Apache-2.0. Text encoder `t5xxl_fp8_e4m3fn_scaled`, which we already ship, with CLIPLoader type `chroma`. Template: CFGGuider 3.5, BasicScheduler beta 26 steps, ModelSamplingAuraFlow 1, EmptySD3LatentImage, T5TokenizerOptions(0,0) |
| `qwen-image`                    | **Update**                   | Qwen-Image-2512 is the newer release and sits at the commit we already pin                                                          | [Comfy-Org/Qwen-Image](https://huggingface.co/Comfy-Org/Qwen-Image) `qwen_image_2512_fp8_e4m3fn.safetensors` (20.43 GB, sha `5dc80554…`) at `1f12b17b…`. Same encoder and VAE. Apache-2.0. Template: 1328x1328, 50 steps, cfg 4, euler/simple, AuraFlow shift 3.1, plus the card's Chinese negative prompt                                                                                                              |
| `qwen-image-distill`            | **Retire**                   | A 2025 community distill kept in Comfy's `non_official/` folder; there is no 2512 version                                           | Replace with 2512 + [lightx2v Lightning](https://huggingface.co/lightx2v/Qwen-Image-2512-Lightning) 4-step (cfg 1). The only no-code way is the merged file `qwen_image_2512_fp8_e4m3fn_scaled_comfyui_4steps_v1.0.safetensors` (20.44 GB). See ticket 9                                                                                                                                                                |
| `z-image-turbo`                 | **Keep**                     | Still the current release; Apache-2.0; pins `6fc90a3b` still main                                                                   | Optional int8 files for NVIDIA (section 3)                                                                                                                                                                                                                                                                                                                                                                              |
| `z-image-base`                  | **Keep**                     | Same; our 30 steps / cfg 4 fits the card (28–50, guidance 3–5)                                                                      | Optional int8 files (section 3)                                                                                                                                                                                                                                                                                                                                                                                         |
| `ideogram4`                     | **Keep + fix**               | No newer open weights; `mu` is wrong                                                                                                | Set `mu` to 0.0 in the manifest and in `backend/src/recipe/profile.rs:371`. Add a non-commercial label                                                                                                                                                                                                                                                                                                                  |
| `sdxl-base`                     | **Replace**                  | Plain SDXL 1.0 is far behind its fine-tunes                                                                                         | [SG161222/RealVisXL_V5.0](https://huggingface.co/SG161222/RealVisXL_V5.0) `RealVisXL_V5.0_fp16.safetensors` (6.94 GB, sha `6a35a785…`, VAE built in, openrail++, commercial use OK). Card: DPM++ SDE Karras 30+ steps, or DPM++ 2M Karras 50+. Runs on the existing `sdxl` arch                                                                                                                                         |
| `sd15`                          | **Retire** (keep the arch)   | Very old; still needed for the 5 SD1.5 ControlNets and users' own checkpoints                                                       | If kept: [Comfy-Org/stable-diffusion-1.5](https://huggingface.co/Comfy-Org/stable-diffusion-1.5) `v1-5-pruned-emaonly-fp16.safetensors` (2.13 GB, half the size, sha `e9476a13…`, ungated)                                                                                                                                                                                                                              |
| `sd35-large`                    | **Retire**                   | Stability's last open image model (Oct 2024); nothing newer is coming                                                               | If kept: [Comfy-Org/stable-diffusion-3.5](https://huggingface.co/Comfy-Org/stable-diffusion-3.5) `sd3.5_large_fp8_scaled.safetensors`. One ungated 14.9 GB file replaces four gated downloads (about 23 GB)                                                                                                                                                                                                             |
| `sd35-large-turbo`              | **Retire**                   | Same, and there is no ungated Comfy-Org copy                                                                                        | None                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `pony-v6`                       | **Keep + label**             | Still the standard for its style; Pony V7 is weaker (the card itself says "much weaker" tags and "faces may degrade significantly") | Show the modified FAIPL-1.0-SD license: no inference in monetized apps or sites. Our pinned LyliaEngine mirror wrongly tags it `cdla-permissive-2.0`. The real source is [Civitai 257749](https://civitai.com/models/257749)                                                                                                                                                                                            |
| `noobai-vpred`                  | **Replace** (or label NC)    | Its license bans commercial use of the model _and_ of the images                                                                    | Option A: Anima (section 5). Option B, no code needed, on `sdxl`: Animagine XL 4.0 `animagine-xl-4.0-opt.safetensors` (6.94 GB, openrail++, commercial OK, Euler a / cfg 5 / 28 steps) or Illustrious-XL v2.0 (OnomaAIResearch) (openrail-m, no official settings). Option C: Neta-Lumina or NetaYume v4 (Apache-2.0, core Lumina2 support; the Gemma encoder terms were not checked)                                   |

**Settings we didn't recheck:** the Flux.1 Dev and Schnell template defaults. Our manifests (dev 20 steps / cfg 1; schnell 4 steps / cfg 1) match the usual values.

---

## 3. Better files for 12–16 GB cards

These are smaller or faster files that ComfyUI loads with no extra nodes. They are offered as _extra_ choices, not replacements, because the int8 and nvfp4 formats don't work on every card.

**Which format runs where.** int8 / int8_convrot came in ComfyUI v0.27 (with RTX 20-series support), so it already works on our v0.28. It needs NVIDIA and does not run on the CPU. On AMD it has open bugs ([#17422](https://github.com/Comfy-Org/ComfyUI/issues/17422), [#17597](https://github.com/Comfy-Org/ComfyUI/issues/17597)). Keep the bf16/fp8 file as the fallback for AMD and Intel. nvfp4 is only worth offering on RTX 50-series cards.

| Blueprint                | Today                                             | Smaller / faster option                                                                          | Saving                               | Notes                                                                                                      |
| ------------------------ | ------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------ | ---------------------------------------------------------------------------------------------------------- |
| Flux.2 Dev               | Text encoder `mistral_3_small_flux2_fp8` 18.03 GB | `fp4_mixed` text encoder 12.28 GB (same repo)                                                    | ~5.8 GB of download and RAM          | Speed on pre-RTX 50 cards **(unverified)**                                                                 |
| Flux.2 Dev               | `flux2-vae` decoder                               | `full_encoder_small_decoder.safetensors` 0.25 GB (core since v0.19)                              | ~1.4x faster decode, ~1.4x less VRAM | Already used by the current official template                                                              |
| Z-Image Turbo / Base     | bf16 model + `qwen_3_4b` 8.04 GB                  | int8 model 6.2 GB each (sha `be517ebd…` Turbo, `eb2b4706…` Base) + `qwen_3_4b_fp8_mixed` 5.63 GB | About half the model size            | NVIDIA only. nvfp4 (4.51 GB) and `fp4_mixed` encoder (3.48 GB) are for RTX 50 cards                        |
| Krea 2 Raw / Turbo       | `fp8_scaled`                                      | nvfp4 7.67 GB                                                                                    | Big, on RTX 50 only                  | int8_convrot (13.49 GB) and mxfp8 (13.53 GB) also exist; template `image_krea2_turbo_t2i_int8.json`        |
| Ideogram 4               | fp8 9.28 GB x2 + encoder fp8 10.59 GB             | nvfp4_mixed 5.49 GB x2 + encoder nvfp4 6.31 GB                                                   | ~12 GB, on RTX 50 only               | The int8 files (9.58 GB) are _bigger_ than fp8, so skip them                                               |
| Chroma (after replacing) | n/a                                               | Ship `Chroma1-HD-fp8mixed` (9.19 GB), not bf16 (17.80 GB)                                        | ~8.6 GB                              | Fits the 12 GB minimum comfortably                                                                         |
| Flux.1 Dev               | 23.80 GB bf16                                     | BFL `FLUX.1-dev-NVFP4` 9.19 GB (gated, RTX 50)                                                   | ~14 GB                               | BFL's `FLUX.1-dev-FP8` (12.33 GB) exists, but its format and whether ComfyUI loads it are **(unverified)** |
| Qwen Image 2512          | fp8 20.43 GB                                      | nvfp4 19.77 GB                                                                                   | Almost none                          | Keep `minimumVramGb` at 16. For speed, use the Lightning 4-step route instead                              |
| SD 3.5 (if kept)         | 4 gated files, ~23 GB                             | `sd3.5_large_fp8_scaled` 14.9 GB, one ungated file                                               | ~8 GB and no login                   |                                                                                                            |

**System RAM note for Flux.2 Dev.** The [Comfy FLUX.2 blog](https://blog.comfy.org) says "24GB+ strongly recommended for high-res". One reader reported about 70 GB of system RAM in use with a 12 GB card. The "64 GB+ RAM" figure going around comes from comments, not from Comfy.

---

## 4. Extras: LoRAs, upscalers, ControlNet and style reference

### LoRAs (`content/loras/`)

All three packs match Civitai. There are two real problems:

- **Missing trigger word (bug).** The Lenovo UltraReal versions 2452071, 2449027 and 1881976 need the trigger `l3n0v0`, but the manifest has `[]`. Add it on those three variants only. The Krea 2 version has no trigger.
- **No sha256 pins.** `content/loras/README.md` says every variant with a `url` must pin a sha256. None of the three packs do.

**More Lenovo variants are available** ([Civitai 1662740](https://civitai.com/models/1662740)):

| Variant                | File                            | Size     | Trigger    |
| ---------------------- | ------------------------------- | -------- | ---------- |
| Ideogram 4.0 (3025161) | `lenovo_ideogram4.safetensors`  | 101 MB   | none       |
| Chroma (2299345)       | `lenovo_chroma.safetensors`     | 106.9 MB | `l3n0v0`   |
| Qwen (2106185)         | `lenovo.safetensors`            | 45.1 MB  | not stated |
| Z-Image Base (2683568) | `lenovo_zimagebase.safetensors` | 81.2 MB  | not stated |

The Z-Image Base variant needs a small code change first. Variants are keyed by arch only, and one `z-image` arch covers both Base and Turbo.

**Other LoRA notes:**

- **Age slider** ([Civitai 2533032](https://civitai.com/models/2533032)) needs a Civitai token to download, because an anonymous download returns 401. Its license lets you sell the images but not the model, requires credit, and allows no derivatives.
- **Cinematic shot** ([Civitai 432586](https://civitai.com/models/432586)) has no Flux.2, Qwen or Chroma versions.

**Blueprints can't bundle a LoRA.** `ModelEntry.role` in `backend/src/blueprints/types.rs` has no LoRA role. Also, `apply_lora_stack` in `backend/src/recipe/lora.rs` uses `LoraLoader`, which feeds both the model and the text encoder. Model-only LoRAs such as Lightning still load through it. This matters for the Qwen Lightning plan (ticket 9).

### Upscalers

| What                                                                  | Verdict                                | Details                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| --------------------------------------------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **SeedVR2** (restore / upscale)                                       | **Add, make it the default "restore"** | In core since v0.28.0 ([PR #14424](https://github.com/Comfy-Org/ComfyUI/pull/14424)), so it works today. Repo [Comfy-Org/SeedVR2](https://huggingface.co/Comfy-Org/SeedVR2) at `a31b4bb0…`, ungated, Apache-2.0. Files: 3B int8 3.46 GB (`c3dec8bc…a157`); 7B int8 8.33 GB (`5aa0d25f…1be6`); 7B sharp int8 8.33 GB (`db48be2f…c366`); VAE `vae/seedvr2_ema_vae_fp16.safetensors` 0.50 GB (`20678548…2ca1`); also `seedvr2_3b_old_int8_convrot` 3.5 GB ("earlier 3B weights, smoother output"). Sizes are on [docs.comfy.org](https://docs.comfy.org/tutorials/utility/seedvr2). There are no official VRAM figures |
| **SUPIR**                                                             | **Move to core, keep as opt-in NC**    | In core since v0.20.1 ([PR #13250](https://github.com/Comfy-Org/ComfyUI/pull/13250)) through `SUPIRApply` (marked experimental) and ModelPatchLoader. kijai's custom node says "FINAL update". Move the files to `model_patches` and drop the custom node. The official template uses `SUPIR-v0Q_fp16.safetensors` (2.66 GB) with an SDXL checkpoint. License: non-commercial                                                                                                                                                                                                                                       |
| **4x-UltraSharp**                                                     | **Fix link + label NC**                | We link a mirror that says "openrail". The author's repo, [Kim2091/UltraSharp](https://huggingface.co/Kim2091/UltraSharp), is cc-by-nc-sa-4.0 and has the byte-identical file (`a5812231…fe01`)                                                                                                                                                                                                                                                                                                                                                                                                                     |
| **New plain upscalers** (load in core through spandrel)               | **Add**                                | ClearRealityV1: Apache-2.0, 4.5 MB (Soft variant `e5c1fff3…98c0`). 4xBHI_dat2_real: CC-BY-4.0, 139.8 MB. 4xBHI_realplksr_dysample_real: CC-BY-4.0, 29.6 MB. UltraSharpV2: NC, 139.8 MB (Lite 29.6 MB). For dates: Nomos2 is from 2024-10-09 and BHI from 2024-12-16                                                                                                                                                                                                                                                                                                                                                 |
| Nomos, Real-ESRGAN                                                    | Keep                                   | CC-BY-4.0 and BSD-3                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| PiD ([Comfy-Org/PixelDiT](https://huggingface.co/Comfy-Org/PixelDiT)) | Optional, NC only                      | NVIDIA NSCLv1, "non-commercial (research or evaluation)". Flux.2 4-step int8 is 1.59 GB                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Z-Image Turbo 2K upscale template                                     | Worth copying                          | Core only: upscale model, then rescale, then a Z-Image Turbo img2img pass                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| Ultimate SD Upscale (GPL-3.0)                                         | Keep                                   | Last updated 2026-06-22                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |

### ControlNet and style reference

- **Drop two logins.** [Comfy-Org/Flux-1-Redux-Dev](https://huggingface.co/Comfy-Org/Flux-1-Redux-Dev) (`b23a47a2…`) and [Comfy-Org/stable-diffusion-3.5-controlnets](https://huggingface.co/Comfy-Org/stable-diffusion-3.5-controlnets) (`714fda37…`, under `split_files/controlnet/`) are ungated and byte-identical to our current pins. Their licenses don't change: Flux.1 dev non-commercial and the Stability Community License.
- **Z-Image ControlNet (new).** Fun Union 2602 Turbo lite is 2.02 GB (`3ea098db…ee35`); full is 6.71 GB. Base versions are the same sizes. It runs through core `ModelPatchLoader` + `ZImageFunControlnet` (experimental). The Tile-2.1-lite file has the key core looks for, so it should load, though it is not tested in a run. The test `controlnet_families_name_an_arch_that_runs_its_own` in `backend/src/recipe/profile.rs` lists Z-Image under `without`, so it must change.
- **Qwen-Image ControlNet.**
  - DiffSynth model patches: 2.27 GB each, used by the template `image_qwen_image_controlnet_patch.json`.
  - 2512 Fun Union 2602: 3.51 GB, using core `ControlNetLoader` + `ControlNetApplyAdvanced`.
- **Flux.2: there is no core ControlNet.** The Fun file's keys match no core loader. Use core `ReferenceLatent` as a "reference image" mode instead, the same way the official template does.
- **Krea 2 style reference: add it.** `loras/krea2_style_reference.safetensors` (457 MB, `f50df5a9…82b8`) sits at the same commit both Krea 2 Blueprints pin. All its nodes are core: `TextEncodeQwenImageEditPlus`, `FluxKontextMultiReferenceLatentMethod`, `LoraLoaderModelOnly`. The Krea 2 pose ControlNet needs a custom node, so skip it.
- **Flux.1 style and control.**
  - USO ([Comfy-Org/USO-1.0](https://huggingface.co/Comfy-Org/USO-1.0)) is all core and reuses the `sigclip_vision_patch14_384` encoder we ship. Pin the new repo name: the template still says `USO_1.0_Repackaged`, which now redirects.
  - Shakker Union Pro 2.0 (4.28 GB, ungated, NC) should load through core `ControlNetLoader` (untested).
- **Anima control (LLLite).** Needs ComfyUI v0.29+. Some files are named "test", so treat them as experimental. Their license was not checked.
- **No option:** Ideogram 4 has no control or reference code, and no Chroma ControlNets exist.
- **Risk:** IPAdapter_plus has been "maintenance only" since 2025-04-14. comfyui_controlnet_aux is still active.

---

## 5. New model families worth adding (ranked)

Ranked by quality for the effort and license. The "AA Elo" numbers are from the text-to-image board.

| #   | Model                                       | Quality evidence                                                                                               | VRAM                                                                                 | License                                                                              | ComfyUI             | Effort            |
| --- | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------ | ------------------- | ----------------- |
| 1   | **FLUX 3 Image Klein** (BFL, 5.6B)          | AA 1039, tied 3rd–5th. BFL: +91 Elo over FLUX.2 klein 9B, "Leading open weights quality with fewer parameters" | "As little as 8GB" with int8; ~4 s on a 5090, under 9 s on a 4070                    | FLUX Kommunity: free commercial use under US$5M revenue, with duties (section 7)     | v0.41+              | Low               |
| 2   | **Qwen-Image 2.1 + Turbo** (Alibaba, 7B)    | AA 1047. [Arena](https://lmarena.ai/leaderboard): "Best open model, 86% of the frontier score"                 | No official figure; 12–16 GB is a guess                                              | **Qwen Research License: non-commercial**                                            | v0.37+              | Medium (new arch) |
| 3   | **Anima** (CircleStone, 2B anime)           | 2.03M downloads in 30 days, 2,693 likes                                                                        | ~8 GB (guess)                                                                        | **Non-commercial model**; images can be sold; NVIDIA Open Model License also applies | v0.11+, works today | Very low          |
| 4   | **MOSS-Image** (OpenMOSS, 5B)               | 4.70M downloads on the Comfy repo; no AA score                                                                 | README's 3.65 GiB was measured with 14 GiB of system RAM in use, so it isn't a floor | Apache-2.0 on HF (the README states it only for the code)                            | v0.42+              | Low–medium        |
| 5   | **ERNIE-Image + Turbo** (Baidu, 8B)         | AA 914 / 907. LongTextBench 0.9733, GenEval 0.8856                                                             | Card says 24 GB; no official fp8                                                     | Apache-2.0                                                                           | v0.19+, works today | Very low          |
| 6?  | **Ming-Image 0.2 Design** (inclusionAI, 6B) | AA #1 at 1093, but the card calls it "preliminary"                                                             | Only for 16–24 GB cards with 32 GB+ system RAM; tested on one 80 GiB GPU             | MIT                                                                                  | v0.38+              | Medium            |

**Details for building each one:**

1. **FLUX 3 Image Klein.** Repo: [black-forest-labs/flux-3-image-klein-comfy](https://huggingface.co/black-forest-labs/flux-3-image-klein-comfy). It is gated with automatic approval, so users need an HF token but no wait. Files (full hashes are in the appendix):
   - Distilled model: `flux3-image-klein-int8-convrot` 5.83 GB, bf16 11.10 GB, nvfp4 5.28 GB.
   - Base model: int8 5.81 GB, bf16 11.08 GB, nvfp4 5.26 GB.
   - Text encoder: `qwen3vl_4b_int8_convrot` 4.86 GB. This is a new download for us: it's byte-identical to Krea 2's int8 copy, but we ship Krea 2's fp8 one.
   - VAE: watch out, see the box below.
   - Optional prompt upsampler: `qwen3.5_9b_flux3_prompt_upsampler_w4a8` 6.72 GB.
   - New download in total: about 10.7 GB.

   Graph: UNETLoader → CLIPLoader(type `flux3`) → CLIPTextEncode (positive and negative) → EmptyFlux2LatentImage → KSampler → VAEDecode. Distilled: 16 steps, euler/simple, cfg 1. Base: 50 steps, cfg 3.5. The template turns the prompt upsampler (TextGenerateV2) on by default. We can leave it off or point it at our own Prompt Tools.

   > **VAE name clash.** FLUX 3's `vae/flux2-vae.safetensors` (sha `868fe7b3…`) has the **same name but different bytes** from the one we ship with Flux.2 Dev (`d64f3a68…`). If we download both, they will overwrite each other in the models folder. Either ship FLUX 3's copy under its own name, or test that ours works and reuse it **(untested)**.

2. **Qwen-Image 2.1.** Repo: [Comfy-Org/Qwen-Image-2.1](https://huggingface.co/Comfy-Org/Qwen-Image-2.1).
   - Model: int8 7.26 GB or turbo int8 7.26 GB.
   - VAE: 0.68 GB, a new 64-channel VAE that supports transparency (RGBA).
   - Text encoder: `qwen3vl_8b` w4a8 6.31 GB or int8 9.35 GB. Whether our Ideogram fp8 copy works in its place is **(unverified)**.
   - Base graph: `QwenImage21Cache` + CLIPLoader `qwen_image` + `TextEncodeQwenImage21`, KSampler 25 steps / cfg 1 / euler / simple, 1024².
   - Turbo graph: SamplerCustomAdvanced + CFGGuider 1 + ManualSigmas, 8 steps.
   - The optional prompt rewriters (PE models) are also non-commercial.
   - Worth it only as a clearly labelled "research use" Blueprint.
3. **Anima.** Repo: [circlestone-labs/Anima](https://huggingface.co/circlestone-labs/Anima).
   - Files: model 4.18 GB, text encoder `qwen_3_06b_base` 1.19 GB, and `qwen_image_vae`, which is byte-identical to the one we ship.
   - Template `image_anima_base_v1`: UNETLoader, CLIPLoader(type `stable_diffusion`), KSampler 30 steps, cfg 4, euler/simple, with a negative prompt. The card instead suggests 30–50 steps, cfg 4–5 and er_sde. Pick one set, not a mix.
   - Turbo: the `anima-turbo-v1.2` checkpoint, or the official turbo LoRA at 8 steps, cfg 1.
4. **MOSS-Image.** Pick the `qwen3.5_9b_int8_convrot` text encoder (9.75 GB). It is the same file as the Prompt Tools 9B download, so users who have Prompt Tools get it for free. The template defaults to a different w4a8 encoder.
   - Model: int8 5.41 GB.
   - VAE: flux2 VAE or the small one.
   - Settings: KSampler 25 steps, cfg 2.5, er_sde/simple, plus `SkipLayerGuidanceDiTSimple` at layer "22".
5. **ERNIE-Image.**
   - Model: bf16 only, 16.07 GB.
   - Text encoder: `ministral-3-3b`, 7.72 GB.
   - VAE: `flux2-vae`, the same file we ship.
   - Base: 20 steps, cfg 4 in the template (the card says 50). Turbo: 8 steps, cfg 1 with ConditioningZeroOut.
   - Simple to build, but the size makes it a 24 GB-card model.
6. **Ming 0.2.**
   - Model: int8 6.18 GB.
   - Text encoder: huge, 12.81–19.51 GB.
   - VAE: its own (0.25 GB).
   - Defaults: 2048², 12 steps, cfg 1.
   - Add only if we want a "big card" tier.

**Also looked at, not top picks:**

- HiDream-O1 (MIT, AA 978)
- Fibo 2.0 (AA 1037, but the Comfy mirror is CC BY-NC and the local templates are edit-only)
- Mage-Flow (MIT; the upstream repo is gone; needs v0.29)
- Boogu-Image 0.1 (Apache-2.0, ~10B; its encoder is the same file as our Ideogram one)
- Lens (license tag "other"; 13.24 GB text encoder)

**Rejected:**

- MiniMax H3-Image: its license excludes the EU, UK, South Korea and the US.
- Chroma1-Radiance and Chroma1-Flash exist, but Chroma1-HD is the main line.

---

## 6. Edit with words (ranked)

**How it fits the app today.** The app has no edit mode. `backend/src/recipe/img2img.rs` rejects "edit" (the error is at line 113). Tests at line 563 and in `shipped_tests.rs:2317` check that. An edit flow is basically img2img plus one extra node that feeds the source picture to the model as a _reference_. Every pick below uses core nodes only.

| Rank | Model                                   | Edit quality (AA editing board)                              | New download                                                                                                                                                   | VRAM                                                                                  | License                                           | Fit                                                                                                                                                                                                                                                                                         |
| ---- | --------------------------------------- | ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0    | **Flux.2 Dev, Edit mode**               | 1000 (the board's reference point); ImgEdit 4.35, GEdit 7.41 | **Nothing**                                                                                                                                                    | Same as today (16 GB+)                                                                | Non-commercial; outputs clause is unclear (see 7) | LoadImage → ImageScaleToTotalPixels → VAEEncode → `ReferenceLatent` on the prompt. Fits `flux2.rs`                                                                                                                                                                                          |
| 1    | **FLUX.2 [klein] 4B Edit** (default)    | 942 (weakest of the picks)                                   | One 4.07 GB file: `flux-2-klein-4b-fp8.safetensors` from [black-forest-labs/FLUX.2-klein-4b-fp8](https://huggingface.co/black-forest-labs/FLUX.2-klein-4b-fp8) | 8.4 GB measured on a 5090, so plan on 12 GB. 8 GB only with offloading **(untested)** | Apache-2.0                                        | Text encoder is byte-identical to Z-Image's `qwen_3_4b`; VAE is the one Flux.2 Dev pins. Same `flux2.rs` edit branch, but with CFGGuider 1 + Flux2Scheduler 4 steps instead of FluxGuidance + BasicGuider                                                                                   |
| 2    | **Qwen-Image-Edit-2511** (high quality) | 992; ImgEdit 4.51, GEdit 7.88                                | One 20.53 GB file: `qwen_image_edit_2511_fp8mixed`                                                                                                             | `minimumVramGb` 16; 24 GB comfortable (guess)                                         | Apache-2.0                                        | Encoder and VAE are byte-identical to our Qwen Image pins. Template: `TextEncodeQwenImageEditPlus`, `FluxKontextImageScale`, `FluxKontextMultiReferenceLatentMethod` "index_timestep_zero", AuraFlow 3.1, CFGNorm 1. 40 steps / cfg 4, or 4 steps / cfg 1 with the Lightning LoRA (0.85 GB) |
| 3    | **FLUX 3 Image Klein** (edit)           | 1068                                                         | ~10.7 GB (model + encoder)                                                                                                                                     | From 8 GB with int8                                                                   | Kommunity: free under US$5M revenue               | Needs v0.41. Uses `ReferenceMultiLatent` "resize", 16 steps / cfg 1. Same Blueprint as the text-to-image one                                                                                                                                                                                |
| —    | FLUX.2 [klein] 9B                       | 1012                                                         |                                                                                                                                                                |                                                                                       | **Non-commercial, gated**                         | Listed for completeness                                                                                                                                                                                                                                                                     |
| —    | Qwen-Image-2.1                          | 1081, best open model on Arena                               |                                                                                                                                                                |                                                                                       | **Research only**                                 | Up to 10 reference images. The "7B" is only the image model; it also needs an 8B text encoder                                                                                                                                                                                               |
| —    | HunyuanImage 3.0 Instruct               | 1063                                                         | Very large                                                                                                                                                     |                                                                                       |                                                   | Too big for our users                                                                                                                                                                                                                                                                       |

**Skip:**

- Z-Image-Edit: never released.
- Step1X, OmniGen2: weak scores.
- FireRed: 1.1 has only diffusers-format files, and 1.0 is a 40.86 GB bf16 file.
- MiniMax H3: too big, and its license is restrictive.
- Bria Fibo: CC BY-NC.

**Suggested order:** Edit mode on Flux.2 Dev, then klein 4B (Edit and text-to-image share one Blueprint and one download), then Qwen-Edit-2511, then FLUX 3 Klein once ComfyUI is upgraded.

---

## 7. Licenses to watch

**The core gap:** no manifest or `ModelEntry` has a license field. The only license text in the app is a line in the Flux.1 Schnell description. (`frontend/lib/legal.ts` is the app's own license, not a model's.)

### Non-commercial: flag these clearly

| Model / file                                                       | What the license says                                                                                                                                                                                                                                 |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Flux.1 Dev, Flux.1 Redux, Shakker Union Pro, Flux.2 Fun ControlNet | FLUX dev non-commercial                                                                                                                                                                                                                               |
| Flux.2 Dev                                                         | Non-commercial for the model. Clause 2(d) says outputs may be used "for any purpose (including for commercial purposes)". Clause 4(a) bars commercial use of the model, its derivatives "or data". The wording is unclear, not a direct contradiction |
| Flux.2 Turbo LoRA                                                  | A conversion of fal/FLUX.2-dev-Turbo, which is FLUX dev non-commercial. The official file name is `Flux_2-Turbo-LoRA_comfyui.safetensors`                                                                                                             |
| FLUX.2 [klein] 9B                                                  | Non-commercial, gated                                                                                                                                                                                                                                 |
| Ideogram 4                                                         | Weights: non-commercial. The ideogram.ai FAQ says outputs can be used commercially, but the license file's definition says otherwise. Label it "Weights: non-commercial license; check terms before commercial use"                                   |
| Qwen-Image 2.1, 2.1-Turbo and the PE prompt rewriters              | Qwen Research License, "FOR NON-COMMERCIAL PURPOSES ONLY"                                                                                                                                                                                             |
| NoobAI XL V-Pred                                                   | Bans commercial use of the model **and** of its images                                                                                                                                                                                                |
| Pony V6                                                            | Modified FAIPL-1.0-SD: no inference in monetized apps or sites                                                                                                                                                                                        |
| Anima                                                              | Model, derivatives and LoRAs are non-commercial and can't be embedded in any monetized product. Images can be sold. NVIDIA Open Model License also applies. Fine while the app is free                                                                |
| Juggernaut XI and Juggernaut-Z                                     | CC BY-NC (avoid). Juggernaut XL v9 bans paid-API deployment                                                                                                                                                                                           |
| 4x-UltraSharp, UltraSharpV2                                        | cc-by-nc-sa-4.0                                                                                                                                                                                                                                       |
| SUPIR                                                              | Non-commercial                                                                                                                                                                                                                                        |
| PiD (PixelDiT)                                                     | NVIDIA NSCLv1, research or evaluation only                                                                                                                                                                                                            |
| Fibo 2.0                                                           | CC BY-NC 4.0 on the Comfy mirror                                                                                                                                                                                                                      |
| Age slider, Lenovo UltraReal LoRAs                                 | You may sell images, not the model; credit required; no derivatives                                                                                                                                                                                   |

### Free only under a revenue cap

| Model                      | Terms                                                                                                                                                                                                                                                                                                                                                                                                      |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Krea 2** (Raw and Turbo) | Commercial use only under US$1M company revenue a year. You own your outputs. **Content filters are required** (Section 4.2), and you are liable if you skip them (Section 8). That is a duty on us as the app that runs it. Shared copies must be named "Krea …" and include a Notice file                                                                                                                |
| **SD 3.5**                 | Stability Community License: under US$1M revenue, register for commercial use. (The license text itself was not re-read; the repo is gated.)                                                                                                                                                                                                                                                               |
| **FLUX 3 Image Klein**     | FLUX Kommunity v1.0. Free commercial use under US$5M revenue. Commercial users must filter or review outputs before sharing, and label them as AI-made where the law requires it. Outputs can't be used to train competing models. Non-commercial sharing of the model is allowed with the license and an attribution notice. The full LICENSE.md is gated, so the restricted-use list **was not checked** |

### Open (commercial OK)

- **Apache-2.0:** Flux.1 Schnell, FLUX.2 [klein] 4B, Z-Image Base and Turbo, Qwen-Image / 2512 / Lightning / Edit-2511, Chroma1-HD, ERNIE-Image, MOSS-Image (HF tag), SeedVR2, ClearReality, Neta-Lumina (Gemma encoder terms not checked).
- **MIT:** Ming, HiDream-O1.
- **openrail++ / openrail-m:** RealVisXL V5.0, Animagine XL 4.0, Illustrious-XL v2.0.
- **Other open licenses:** Nomos and BHI upscalers (CC-BY-4.0), Real-ESRGAN (BSD-3).

---

## 8. Suggested tickets (in priority order)

1. **`fix(blueprints): download Flux.1 Dev and Schnell from the ungated Comfy-Org repos`.** Schnell is broken today (401). Swap both URLs to the Comfy-Org mirrors (same hashes) and drop `gated: true` from flux-dev.
2. **`fix(ideogram4): use mu 0.0, the template default`.** Change the manifest and `backend/src/recipe/profile.rs:371`.
3. **`fix(loras): add the l3n0v0 trigger and pin sha256 on every LoRA variant`.** Covers the three Lenovo variants and the hashes for all three packs.
4. **`feat(blueprints): add a license and commercial-use field to manifests and show it in the app`.** Fill it in for all 17 Blueprints and the catalog extras, using section 7.
5. **`feat(qwen-image): move to Qwen-Image-2512`.** Change one file and the settings (50 steps, cfg 4, shift 3.1, 1328², negative prompt).
6. **`feat(chroma): replace Chroma v50 with Chroma1-HD fp8mixed`.**
7. **`feat(sdxl): replace SDXL 1.0 Base with RealVisXL V5.0`.**
8. **`feat(edit): add an Edit mode, starting with Flux.2 Dev (ReferenceLatent)`.** Lift the "edit" rejection in `img2img.rs` and add the reference image input. No new downloads.
9. **`feat(blueprints): add FLUX.2 [klein] 4B (text-to-image and edit)`.** CFGGuider + Flux2Scheduler branch in `flux2.rs`. Reuse the Z-Image text encoder and the Flux.2 Dev VAE. Then retire Flux.1 Schnell.
10. **`chore(blueprints): retire Qwen Image Distill, SD 1.5, SD 3.5 Large and SD 3.5 Large Turbo`.** Keep the `sd15` and `sd3.5` archs while catalog ControlNets need them. Offer "Qwen Image 2512 Fast" using the merged Lightning file, or add a bundled-LoRA role later.
11. **`feat(anime): replace NoobAI`.** Quick version: Animagine XL 4.0 on `sdxl`. Fuller version: an `anima` arch and Blueprint (works on v0.28).
12. **`feat(upscale): add SeedVR2 restore and move SUPIR into core`.** Remove the SUPIR custom node. Fix the UltraSharp link and label it NC. Add ClearReality and the BHI upscalers.
13. **`chore(comfyui): upgrade ComfyUI from v0.28 to v0.47`.** This unlocks FLUX 3 Klein, Qwen-Image 2.1, MOSS, Ming, Mage-Flow, Anima LLLite and TextGenerateV2.
14. **`feat(blueprints): add FLUX 3 Image Klein`** (needs ticket 13). Use the int8 model plus the int8 Qwen3-VL 4B encoder. Fix the `flux2-vae` name clash. Show the Kommunity terms and the content-filter duty.
15. **`feat(blueprints): offer smaller int8 / nvfp4 / fp4 files on 12–16 GB cards`.** Start with Z-Image int8 + `qwen_3_4b_fp8_mixed`, plus the Flux.2 small decoder and fp4 encoder. Keep bf16/fp8 as the AMD/Intel fallback.
16. **`feat(controlnet): Z-Image Fun ControlNet, Krea 2 style reference and Flux.1 USO`.** Also re-pin Redux and the SD3.5 ControlNets to the ungated Comfy-Org repos.
17. **`feat(edit): add Qwen-Image-Edit-2511`** (one 20.53 GB file, with the Lightning 4-step option).
18. **Later, optional:** MOSS-Image (reuses the Prompt Tools encoder), ERNIE-Image (24 GB tier), and Qwen-Image 2.1 as a clearly labelled research-only Blueprint.

---

## Appendix: FLUX 3 Image Klein file hashes

From [black-forest-labs/flux-3-image-klein-comfy](https://huggingface.co/black-forest-labs/flux-3-image-klein-comfy) (checked through the HF API, 2026-12-04).

| File                                                                             | Size (bytes)   | sha256                                                             |
| -------------------------------------------------------------------------------- | -------------- | ------------------------------------------------------------------ |
| `diffusion_models/flux3-image-klein-int8-convrot.safetensors`                    | 5,827,874,779  | `847d8933548afd93df4af2cac2498e70891bf28d9dae06d695f536992e168fe2` |
| `diffusion_models/flux3-image-klein-bf16.safetensors`                            | 11,097,404,512 | `c3e9813cdd049c831c836b2e9db61150e49a93fc1a4c63b256494642fee0bd7c` |
| `diffusion_models/flux3-image-klein-nvfp4.safetensors`                           | 5,277,685,632  | `15d421e2558443fcf83ba46f3cd884d9d181c2c7a0a7bdcd2974af234a2d4f5c` |
| `diffusion_models/flux3-image-klein-base-int8-convrot.safetensors`               | 5,807,427,339  | `8949ecfc1bf3871b08be02cf43ec7276a4914e1a86eade6b5eb8f4204426bc92` |
| `diffusion_models/flux3-image-klein-base-bf16.safetensors`                       | 11,076,957,072 | `5c921759dc03663dbb67df11d8e3d317d2d5b893b31b969c95dc77ebf861b19c` |
| `diffusion_models/flux3-image-klein-base-nvfp4.safetensors`                      | 5,257,238,192  | `f99714a57ada7b7f39ebb7d916a1b842324c8ec483943816f5b3ea5c062b08a9` |
| `text_encoders/qwen3vl_4b_int8_convrot.safetensors` (same as Krea 2's int8 copy) | 4,858,559,240  | `32de113cbf8282b02cbff0794b637b9d6676da09314a1db5a30bcea9bf4ee01c` |
| `text_encoders/qwen3vl_4b_bf16.safetensors` (differs from Krea 2's bf16)         | 8,875,719,408  | `f0b24fc5c8d7c0ea6ca909da14c20af5cac53f22506be942c6c956f838b9630f` |
| `vae/flux2-vae.safetensors` (**not** the file we ship)                           | 336,211,292    | `868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3` |
| `text_encoders/qwen3.5_9b_flux3_prompt_upsampler_w4a8.safetensors`               | 6,724,090,780  | `e5d85a7421d197bf5a12474511936ecabce19a833252f16e9310a983194a4458` |
| `text_encoders/qwen3.5_9b_flux3_prompt_upsampler_int8_convrot.safetensors`       | 9,748,113,996  | `cb8cb9b9dcd2569509de755dca54d96fd93a16a7aabfd2f4051f0a144230620f` |
| `text_encoders/qwen3.5_9b_flux3_prompt_upsampler_bf16.safetensors`               | 18,819,722,392 | `f5062a1fba3e63afe5c88349a311903fec06c959b362f1247127e63d5c860ed4` |

## Still unverified

- Whether our `flux2-vae` (`d64f3a68…`) works with FLUX 3 Klein and with the Comfy-Org klein 4B files (expected yes; untested).
- The format of BFL's `FLUX.1-dev-FP8`, and whether ComfyUI loads it.
- The FLUX Kommunity License beyond the US$5M cap: restricted uses, fine-tuning and sharing (the file is gated).
- How fast the `fp4_mixed` text encoders run on cards older than RTX 50.
- Whether int8 files work well on AMD and Intel.
- Official VRAM figures for Qwen-Image 2.1, Qwen-Edit-2511, SeedVR2 and Anima.
- Whether Qwen-Image 2.1 works with our fp8 Qwen3-VL 8B encoder.
- When Ideogram 4.5 weights will come out (only API templates exist today).
