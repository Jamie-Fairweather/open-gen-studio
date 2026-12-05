# Open Gen Studio - Product & Architecture Plan

> **Two parts.** [Part 1](#part-1--the-app-today) describes the app as it ships today. [Part 2](#part-2--later-not-built-yet) is the direction: nothing in it exists yet. When the two disagree with the code, the code wins: prefer [`docs/contributing/`](./contributing/), `RecipeArch::ALL` / generated `RECIPE_ARCHES` and Creator `ARCHES` in [`frontend/lib/creator-arches.ts`](../frontend/lib/creator-arches.ts).

## Vision

Build a **local AI runtime platform** - not “another ComfyUI frontend.”

Think **Steam / Docker Desktop for local generative AI**: the app installs runtimes, models, and dependencies; queues jobs; manages the GPU; and exposes a simple UI. Inference always happens in external engines. Media modalities: **image → audio → video → 3D** (in that product order). Today only image ships, on ComfyUI.

**Day-one promise:** pick an Official Blueprint (e.g. Z-Image Turbo) → one-click install → generate. End users never touch GitHub, Python, or node packing by hand. (We may _host_ Official Blueprint manifests on GitHub for the app to fetch - that is an implementation detail, not a user workflow.)

---

## Core Principles

1. **The app never performs inference.** It orchestrates: install, start/stop services, queue jobs, unify results.
2. **Engines stay outside the app.** Today the only engine is ComfyUI, driven by `backend/src/comfy/`. Other engines join later behind a shared runtime interface ([Part 2](#runtime-plugin-interface)).
3. **Publish Blueprints, not workflows.** A Blueprint is arch + models + sampler + capabilities. The host **compiles** a Comfy API graph at generate time - we do not ship frozen `workflow.api.json` as the product path. The compiler lives in `backend/src/recipe/` (`RecipeArch`); that is a code name, not product copy.
4. **Two data planes - never mix them.** Local app state (jobs, model install ledger, gallery) vs Official manifests (read-only files; Official ships in-repo today).
5. **No hosted marketplace database.** Official manifests are files the app reads; not a public cloud DB. A later **Registry** adds extras into the user's **Catalog** — still not a hosted marketplace DB.
6. **99% User Mode, 1% Creator Mode.** Most people never see a node graph. Creator is **New blueprint** / **Edit blueprint** - the app never embeds ComfyUI; people who want the node graph use ComfyUI itself.

---

# Part 1 — The app today

## Mental Model (UI language)

Canonical terms: [`CONTEXT.md`](../CONTEXT.md).

| Layer             | Meaning                                                                | Examples                                                     |
| ----------------- | ---------------------------------------------------------------------- | ------------------------------------------------------------ |
| **Engine**        | Underlying AI stack                                                    | ComfyUI (the only one today)                                 |
| **Runtime**       | Installed, managed instance of an Engine                               | Official ComfyUI Windows Portable under app data             |
| **Blueprint**     | Installable capability package                                         | “Z-Image Turbo”, “Flux Dev”, “SDXL Base”                     |
| **Catalog**       | One set of installable things (Blueprints, LoRAs, upscalers, Runtimes) | Official + Mine (later Registry extras)                      |
| **Not installed** | Catalog row you cannot use yet                                         | Official Z-Image before install                              |
| **Installed**     | Catalog row that is ready                                              | Official Z-Image after Downloads finishes                    |
| **Downloads**     | Transfer queue while a Catalog row is installing                       | Runtime extract, model HTTP                                  |
| **Gallery**       | All outputs with metadata                                              | Lightroom-style library                                      |
| **Registry**      | Later: place to **Save to catalog** or **Save & install** extras       | Not in the app today ([Part 2](#registry-and-catalog-cache)) |

Origin is a pill on the row (**Official**, **Mine**, **Registry**), not a list section. Do not say Preset, Projects, Resources, or Available.

Users install **capabilities** (“cinematic images”). Power users can still open Comfy when they want.

---

## Data planes (critical separation)

Keep these mentally and in code as **two different systems**:

| Plane                  | What it stores                                                                  | Where it lives                           | Who reads/writes                                 |
| ---------------------- | ------------------------------------------------------------------------------- | ---------------------------------------- | ------------------------------------------------ |
| **Local store**        | Jobs, gallery, model install ledger, runtime installs, download queue, settings | **SQLite owned by Rust**                 | Rust writes natively; UI via Tauri IPC / events  |
| **Official manifests** | Official Blueprint / LoRA files, model download URLs/hashes                     | **In-repo Official** today; GitHub later | App **reads** only; authors publish via git / PR |

The user's **Catalog** is the product set (Not installed / Installed). Official rows are listed from Official manifests, Mine rows from `blueprints/user/` in the library folder. A row is Installed when every model file it needs is in the install ledger (`model_assets`) and still on disk; there is no separate "installed Blueprint" table.

Do **not** put Official manifests into SQLite as source of truth.

There is **no** hosted Open Gen Studio database for Catalog rows.

### Why not ZenStack

ZenStack is a poor fit here and is **not used**:

- Single-user desktop - access policies add nothing.
- Rust is the orchestrator and must write job/download/runtime state directly; putting the DB behind Next/ZenStack forces an extra localhost HTTP hop and an always-on Node data server for no real gain.
- Official manifests are files, not an ORM-backed multi-tenant DB - ZenStack’s strengths never apply.
- UI can get live updates via **Tauri events** + IPC queries; no need for a Next CRUD layer.

Revisit only if we later build a real multi-user cloud product. Not for the local store.

---

## Architecture

```
+------------------------------------------------+
|                  Next.js UI                    |
|  Image · Tools · Creator · Downloads · …       |
+----------------------|-------------------------+
                       |  Tauri IPC + events
                       |  (queries, commands, progress)
+------------------------------------------------+
|               Rust / Tauri host                |
|  SQLite (local store)                          |
|  GPU job queue · Download Manager              |
|  GPU detect · ComfyUI supervisor               |
|  Recipe compiler · model install ledger        |
+----------------------|-------------------------+
                       |  HTTP + WebSocket on 127.0.0.1
                    ComfyUI (Windows Portable)
                       |
                 CUDA / ROCm / XPU
                       |
                   Local GPU

Official manifests: content/blueprints/, content/loras/ (helper LoRAs; bundled)
```

**Implication:** Next.js stays a **UI shell** (static export / Tauri `frontendDist`). All durable local state and orchestration live in Rust. No Next.js API routes.

### Stack (this repo)

| Area               | Choice                                 | Notes                                     |
| ------------------ | -------------------------------------- | ----------------------------------------- |
| Shell              | **Tauri 2**                            | `backend/`                                |
| UI                 | **Next.js 16 + React 19 + Tailwind 4** | coss/Base UI; talks to Rust via IPC       |
| IPC types          | **Specta / tauri-specta**              | Generated into `frontend/lib/generated/`  |
| Local store        | **SQLite in Rust** (`rusqlite`)        | Single writer next to the orchestrator    |
| Host logic         | **Rust (Tauri)**                       | Processes, GPU, downloads, jobs           |
| Official manifests | **Bundled Official**                   | Files; install state is the SQLite ledger |
| Realtime UI        | Tauri events + client state (Zustand)  | e.g. job progress / gallery inserts       |
| Inference          | ComfyUI only                           | GPU-first                                 |

### Local store access

- Rust opens SQLite in the library folder; owns migrations (`backend/src/db/migrate.rs`) and writes.
- UI uses Tauri **commands** for reads/writes it initiates (list gallery, enqueue job, update settings).
- Long-running host work **emits typed events** (`jobs://updated`, `downloads://progress`, `gallery://updated`, …) so the UI stays live without polling.
- Next.js does not own or proxy the database.

---

## Two Modes

### User Mode (default)

Simple form synthesized from the Blueprint’s **arch + capabilities** (not a frozen per-node UI schema):

- Prompt / negative prompt (when capable)
- Size, seed, steps, CFG / guidance, sampler / scheduler
- LoRA stack + Refine (shared LoRAs / upscalers — not per-blueprint models)
- Batch count (one job per image, each with its own random seed, or increasing seeds after a fixed one) + variations grid
- Prompt library (recent and saved prompts, with search), style chips that add style words to the prompt, and wildcards (`{red|blue}` picks one option per image)
- Generate → GPU job queue → Gallery
- **Tools** (Image to Prompt on one to six pictures: a prompt for one, or for several their common style, one prompt each, or what is different; Prompt Enhancer) - Comfy utility jobs (Qwen3.5 9B or 4B on ComfyUI's built-in `TextGenerateV2` node) that write back into the Image studio

No graph. No nodes. Only the Image tab shows for now: Video and Audio get a tab once a Blueprint of that kind can generate. A Blueprint's `category` and each gallery row's `category` are the same `MediaCategory` enum (`backend/src/media.rs`).

### Creator Mode (advanced)

**New blueprint / Edit blueprint:** choose arch → fill model slots → sampler/defaults/capabilities → save to the Catalog as Mine (`blueprints/user/<id>/` in the library folder). No Comfy UI or capture in-app.

Promoting a user pack into `content/blueprints/` is a manual copy / PR - the app never writes Official.

---

## Image Blueprints

A Blueprint is a versioned package. For **image / txt2img**, the compile payload lives in `backend/src/recipe/` — not a frozen Comfy graph.

```
Blueprint
├── Metadata          (name, category, tags, VRAM, license)
├── Arch + flowType   (e.g. z-image / txt2img)
├── Models            (role, filename, path, URL, sha256)
├── Sampler / scheduler + defaults
├── Capabilities      (negative, loras)
├── customNodes[]     (optional, Official only: name + https repo + pinned commit)
└── Thumbnail / documentation
```

Every shipped Official Blueprint is compiled in Rust tests (`backend/src/recipe/shipped_tests.rs`).

Supported arches: `z-image`, `krea2`, `flux`, `flux2`, `flux3`, `ideogram4`, `sdxl`, `sd15`, `pony`, `qwen-image`, `illustrious`, `sd3.5`, `chroma`, `moss-image`, `ernie-image`, `qwen-image-2.1` - see [`architecture-catalog.md`](./contributing/architecture-catalog.md), [`content/blueprints/README.md`](../content/blueprints/README.md), and [`adding-model-architectures.md`](./contributing/adding-model-architectures.md).

Official packs today: `z-image-turbo`, `z-image-base`, `krea2-turbo`, `krea2-raw`, `ideogram4`, `pony-v6`, `flux-dev`, `flux2-dev`, `flux2-klein-4b`, `flux3-image-klein`, `sdxl-base`, `animagine-xl-4`, `qwen-image`, `qwen-image-2512-fast`, `qwen-image-edit-2511`, `chroma`, `moss-image`, `ernie-image`, `ernie-image-turbo`, `qwen-image-2-1`.

### Models (download)

```json
{
  "models": [
    {
      "role": "unet",
      "filename": "z_image_turbo_bf16.safetensors",
      "path": "diffusion_models",
      "url": "https://huggingface.co/Comfy-Org/z_image_turbo/resolve/<commit>/split_files/diffusion_models/z_image_turbo_bf16.safetensors",
      "sha256": "<64 hex digits>"
    }
  ]
}
```

Install lands files in the shared library: `models/<path>/<filename>` in the library folder (wired into Comfy via `extra_model_paths.yaml`). A file counts as installed once it passed its checks and is recorded in the install ledger (`model_assets`); readiness is a ledger lookup plus a size check on disk (`model_assets::InstalledModels::file_ready`). Remote sizes (HEAD/Range probe) are only for display. Every Official download pins a `sha256`, and its Hugging Face link names a commit rather than `main` (`bun scripts/pin-hashes.mjs` fills both in); a file that doesn't match is deleted and the step fails. User packs may add one.

### Shared libraries (not blueprint `models[]`)

| Library   | Location                                                                               | Notes                                           |
| --------- | -------------------------------------------------------------------------------------- | ----------------------------------------------- |
| LoRAs     | User packs (+ `content/loras` helpers a Blueprint offers)                              | Arch-filtered stack at generate                 |
| Upscalers | `models/upscale_models/` (+ SeedVR2 in `diffusion_models/`, SUPIR in `model_patches/`) | Refine UI: SR / USDU / SeedVR2 / SUPIR - shared |

---

## Official Blueprints and the Catalog

**Official Blueprints ship inside the app** — they are Catalog rows with origin Official, often **Not installed** until Downloads finishes. That is not the Registry.

```
content/blueprints/<id>/
  manifest.json        # arch, models, defaults, capabilities
  thumbnail.png        # optional
```

No `workflow.api.json`. No `controls[]`. See [`content/blueprints/README.md`](../content/blueprints/README.md).

```
Catalog (one set; dialogs filter by kind)
├── Not installed | Installed
└── origin pill: Official | Mine
```

Install always goes through Downloads.

### Install / generate flow (Official)

```
App lists Official manifests
  → User picks a Catalog Blueprint → ensure Comfy runtime + models (+ nodes)
  → Compile Comfy API graph from arch + Blueprint + live settings
  → POST Comfy /prompt → follow progress → Gallery
```

Incremental, like npm: files already in the ledger (and ComfyUI, if installed) are skipped.

---

## ComfyUI runtime

How we ship/install ComfyUI under the host (researched against Comfy-Org options).

### Options considered

| Option                                                                                    | What it is                                                                                                                                                                                                                                                                                 | Verdict for Open Gen Studio                                             |
| ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------- |
| **Official Windows Portable**                                                             | Self-contained folder: `python_embeded` + `ComfyUI` + run/update scripts. Published on [ComfyUI releases](https://github.com/comfyanonymous/ComfyUI/releases) / [portable docs](https://docs.comfy.org/installation/comfyui_portable_windows). GPU-specific builds (NVIDIA / AMD / Intel). | **Chosen on Windows**                                                   |
| **Comfy Desktop** ([Comfy-Org/Comfy-Desktop](https://github.com/Comfy-Org/Comfy-Desktop)) | Official multi-install _launcher_ app; provisions “standalone” envs. Explicitly not for headless/server use.                                                                                                                                                                               | **Do not depend on it** - we _are_ the launcher                         |
| **comfy-cli / git + venv**                                                                | Scriptable clone + pip/uv into a venv                                                                                                                                                                                                                                                      | Candidate for Linux/macOS later; more CUDA/pip failure modes on Windows |
| **Community mega-portables** (e.g. preloaded custom-node packs)                           | Third-party fat archives                                                                                                                                                                                                                                                                   | Avoid as default - size, trust, version drift                           |

### What ships

**Windows only.** The app installs the **official ComfyUI Windows Portable** that matches the chosen GPU, from one pinned release (`COMFY_PINNED_VERSION` in [`backend/src/pins.rs`](../backend/src/pins.rs)):

- NVIDIA (modern): `ComfyUI_windows_portable_nvidia.7z`
- NVIDIA (older drivers / CUDA 12.6): `ComfyUI_windows_portable_nvidia_cu126.7z`
- AMD: `ComfyUI_windows_portable_amd.7z` (hardware QA pending)
- Intel: `ComfyUI_windows_portable_intel.7z` (hardware QA pending)

Detection, the vendor picker and the matrix: [`gpu-support-plan.md`](./gpu-support-plan.md).

Flow:

```
Detect GPU (or use the saved vendor) → pinned archive URL + SHA-256
  → download (.7z into a .part file; resumes with Range + If-Range; SHA-256 checked)
  → extract next to the live tree, check it, then swap it into the library's runtimes/portable/
       (a junction to a short folder under %USERPROFILE%\.ogs when that path is too deep for pip)
  → write extra_model_paths.yaml → shared models folder
  → start: python_embeded\python.exe -s ComfyUI\main.py
       --listen 127.0.0.1 --port <free port the OS picks for each launch>
       --disable-auto-launch (we own the UI)
  → wait until its HTTP API answers; the runtime_installs row tracks install and process state
```

Why portable (not “build our own venv”):

- No system Python / Git / CUDA toolkit required
- Official, relocatable, same artifact end users already trust
- Matches our orchestrator model: download → extract → supervise process → talk HTTP API
- Updates: a pin bump downloads the new pinned archive and swaps the tree in; the portable's own `update/` scripts are never run

**Not bundling Comfy inside our installer** - too large; installed on demand by first-run setup or the first Blueprint install.

### Host implications

- The downloader extracts **`.7z`** (the portable is 7z, not zip) in pure Rust via **sevenz-rust2**, with progress from uncompressed bytes (`Extracting… N%`).
- The supervisor (`backend/src/comfy/supervisor.rs`) launches `python_embeded\python.exe`, not `run_nvidia_gpu.bat` (bats are for humans; we pass flags ourselves), and restarts ComfyUI when custom nodes changed.
- Shared **model library** outside the portable tree via `extra_model_paths.yaml`, so Blueprint installs don’t duplicate multi‑GB weights per Comfy copy.
- Comfy HTTP is for the host/recipe runner only - not exposed as an in-app node editor.

---

## Host subsystems (Rust)

| Subsystem          | Where                           | Responsibility                                                                                                                     |
| ------------------ | ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| GPU detection      | `backend/src/gpu/`              | Windows: WMI + DXGI + `nvidia-smi`; picks vendor and NVIDIA build. Other OSes report no GPU                                        |
| Download Manager   | `backend/src/download_manager/` | SQLite-backed queue, one worker, one job at a time; pause / resume / cancel; history                                               |
| File transfer      | `backend/src/download/`         | `.part` files, `Range` + `If-Range` resume, retries with backoff, SHA-256 checks, error-page rejection                             |
| ComfyUI supervisor | `backend/src/comfy/`            | Install, start/stop, health, crash watch, custom nodes, logs                                                                       |
| GPU job queue      | `backend/src/gpu_jobs/`         | Generate and Prompt Tools share one ComfyUI, so jobs run one at a time: Queued → Running → Paused / Completed / Failed / Cancelled |
| Install ledger     | `backend/src/model_assets.rs`   | One row per installed model file; Blueprint / LoRA / upscaler / Prompt Tools readiness                                             |
| Recipe compiler    | `backend/src/recipe/`           | `arch` + Blueprint + settings → Comfy API JSON                                                                                     |

### Job record

Prompt, negative, seed, cfg, Blueprint id, outputs, error, timing, metadata → persisted in **local SQLite** by Rust; UI listens to Tauri events for live Gallery / job status.

---

## Local SQLite tables

Tables are **machine-local**. Catalog Blueprints are not authoritative rows here.

- **settings** - key/value: GPU vendor and NVIDIA build choice, one-off migration markers, … (provider tokens live in the OS credential store; which folder is the library lives in `data-root.json`)
- **jobs** - GPU queue + status + params + queue order
- **gallery_items** - outputs + thumbnails + generation metadata, a favourite flag, and Blueprint id, prompt and studio tab (`category`) read out of the metadata (generated columns) so the gallery filters, pages and counts each tab from indexes. Each saved PNG also carries its metadata in a text chunk, so "Rescan gallery folder" (Settings) can list an image put back from the Recycle Bin with its prompt; **gallery_search** is the FTS5 prompt index kept in step by triggers. A `thumbnail_rev` goes up each time a row's thumbnail file is written again; the screens put it (and the row id) in the image URL so the webview never shows a cached picture for a path that now holds another one
- **gallery_name_counters** - the highest `{prefix}_{NNNNN}_` number handed out per day folder and prefix, so a gallery file name is never reused, even after the newest image is deleted
- **runtime_installs** - the installed ComfyUI: version, path, install state, process status, last start error
- **download_jobs** / **download_steps** - the Downloads queue and each job's steps, with progress and errors
- **model_assets** - the install ledger: one row per model file (path under the models folder, URL, size, SHA-256 when checked, completed time), written only after a download passed its checks and was renamed into place
- **prompts** - the prompt library: one row per prompt and negative pair, on the recent list while `used_at` is set (Generate sets it; capped at 200 unsaved rows) and saved while `saved_at` is set

Migrations live in [`backend/src/db/migrate.rs`](../backend/src/db/migrate.rs) (versioned SQL, `user_version`).

---

## Shipped so far

- Next UI + Tauri shell; SQLite in Rust; typed IPC + events
- ComfyUI Windows Portable install (NVIDIA modern / cu126, AMD, Intel) + supervisor + shared models
- First-run setup with hardware check and GPU vendor picker
- Official Blueprints + runtime graph compiler (`backend/src/recipe/`)
- Creator New/Edit blueprint; Mine in Catalog; generate from Blueprints only
- LoRA library + Refine (SR / USDU / SeedVR2 / SUPIR)
- Batch count + variations grid
- Prompt library, style chips and wildcards
- Tools: Image to Prompt + Prompt Enhance (Qwen3.5 on ComfyUI's built-in TextGenerateV2)
- Settings: storage view, cleanup and full uninstall

---

# Part 2 — Later (not built yet)

Everything below is direction, not code. Don't describe it as current in other docs.

## Runtime plugin interface

Once a second engine arrives, each engine would implement roughly:

```
install() · update() · start() · stop() · health() · run(job)
```

with capabilities the UI adapts to:

`generateImage` · `generateAudio` · `generateVideo` · `generate3D` · `transcribe` · `tts` · `chat` · …

Today ComfyUI is wired in directly (`backend/src/comfy/`); there is no plugin loader, no `plugin.json` and no dynamic adapters. Extracting the interface is part of the audio milestone, not before it.

## Unified capability API (app-facing)

Internally route to the right runtime; the UI never talks to an engine directly for normal User Mode:

- `generateImage()` / `generateAudio()` / `generateVideo()` / `generate3D()`
- `transcribe()` / `tts()` / `chat()`

Today the UI calls image-specific commands (generate, Prompt Tools) and the host talks to ComfyUI.

## Other platforms

**Linux / macOS:** prefer **git clone + isolated venv (uv/pip)** or, if stable enough, Comfy-Org [Standalone Environments](https://github.com/Comfy-Org/ComfyUI-Standalone-Environments) (what Comfy Desktop provisions). GPU detection would add ROCm / Metal. Today GPU detection and the portable install are Windows-only, so on any other system the app stops at launch with a plain "Windows only" message.

## Registry and catalog cache

- **Registry:** browse public extras; **Save to catalog** or **Save & install** into the user's Catalog (origin pill **Registry**). Install still goes through Downloads. See [ADR 0001](./adr/0001-catalog-and-registry.md).
- **catalog_cache** (optional table): last-fetched Registry index for offline browse — a cache of the source, not the Catalog itself.
- Official manifests fetched from GitHub instead of only bundled.

## Roadmap

### Next - ControlNet & polish

- ControlNet: shipped for SD 1.5, SDXL (Pony, Illustrious), Flux.1 and Qwen Image (SD 3.5's left with its Blueprints), as the arch profile's `controlnet` family (not a per-Blueprint flag). Depth, pose and line art can be made from a photo (`comfyui_controlnet_aux`, pinned and installed on first use), a pinned catalog downloads ControlNet models with one click (union models are told the control type), any gallery image can be the control image, and a style reference (IP-Adapter Plus on SD 1.5 / SDXL, Flux Redux on Flux.1) is the profile's `style_reference`. Next: ControlNet for Z-Image, Flux.2, Chroma, Krea 2 and Ideogram 4 where model patches exist
- Layout boxes: shipped for FLUX 3 as the arch profile's `layout` (`CreateBoundingBoxes` → `Flux3LayoutPrompt`). The Studio's Layout button opens a canvas at the image's shape to draw, move, resize, label and delete boxes; they are saved with the session and the gallery image, and Reuse settings brings them back
- Auto-update, Official Catalog polish

### Later - Audio

- Whisper, Kokoro (+ optional MusicGen) behind the runtime interface above

### Later - Video

- Wan, CogVideoX, HunyuanVideo
- VRAM-aware scheduling / resource locks

### Later - 3D generation (after audio & video)

- Runtime for **Trellis2** (and similar image/text → 3D models)
- Official Blueprints in the Catalog → **3D**
- Gallery support for mesh outputs (e.g. GLB / OBJ) + simple 3D preview in User Mode

### Later - Advanced

- Registry (public extras → Catalog via Save to catalog / Save & install)
- Remote execution, scripting / REST for power users
- Optional static-workflow packaging for power users only (not the default path)

---

## Success criteria (near term)

1. Fresh machine → install an Official image Blueprint (e.g. Z-Image Turbo) → generate without touching a terminal.
2. Creator can author a shareable Blueprint (arch + model slots) into the Catalog as Mine; User Mode synthesizes controls from the Blueprint.
3. Rust owns local SQLite; UI stays live via Tauri IPC/events as jobs update (no ZenStack / Next data API).

---

## Out of scope (for now)

- ZenStack / Next.js-owned local database
- Hosted marketplace / public cloud database for Catalog rows
- Training pipelines
- CPU-only inference as a first-class path for heavy models
- Fully open community uploads before Official + Registry publish pipeline are solid
- Replacing ComfyUI with a custom node editor
- Shipping frozen `workflow.api.json` as the primary Blueprint format

---

## Source

Planning conversation: [ChatGPT - AI Runtime Platform Plan](https://chatgpt.com/share/6a5e4420-b980-83eb-8c01-e7e3c60146ff)
