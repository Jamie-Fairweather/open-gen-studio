# How the app is built

What Open Gen Studio is made of today, and the rules that keep it that way. What comes next is in the [roadmap](../ROADMAP.md). Product words follow [`CONTEXT.md`](../../CONTEXT.md). When this page and the code disagree, the code wins: fix this page.

## Core rules

1. **The app never performs inference.** It orchestrates: install, start and stop services, queue jobs, collect results. ComfyUI does the GPU work.
2. **Engines stay outside the app.** Today the only engine is ComfyUI, driven by `backend/src/comfy/`. Other engines would join later behind a shared runtime interface (see the roadmap).
3. **Publish Blueprints, not workflows.** A Blueprint is a model family (`arch`) plus models, sampler and defaults. The host **compiles** a ComfyUI API graph from it at generate time; we never ship a frozen `workflow.api.json`. The compiler lives in `backend/src/recipe/` (`RecipeArch`); "recipe" is a code name, not product copy.
4. **Two data planes, never mixed.** Local app state (jobs, install ledger, gallery) lives in SQLite; Official manifests are read-only files in the repo.
5. **No hosted marketplace database.** Official manifests are files the app reads. A later **Registry** would add extras into the user's **Catalog**, still without a hosted database.
6. **99% User Mode, 1% Creator Mode.** Nobody sees a node graph. Creator is **New blueprint** / **Edit blueprint** and the LoRA Creator; the app never embeds ComfyUI's own UI.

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
|  SQLite (local store) · install ledger         |
|  GPU job queue · Download Manager              |
|  GPU detect · ComfyUI supervisor               |
|  Recipe compiler · safety checks · updater     |
+----------------------|-------------------------+
                       |  HTTP + WebSocket on 127.0.0.1
                    ComfyUI (Windows Portable)
                       |
                 CUDA / ROCm / XPU
                       |
                   Local GPU

Official manifests: content/blueprints/, content/loras/ (bundled)
```

Next.js is only a **UI shell** (static export, served as Tauri's `frontendDist`). All durable state and orchestration live in Rust. There are no Next.js API routes.

| Area               | Choice                                 | Notes                                     |
| ------------------ | -------------------------------------- | ----------------------------------------- |
| Shell              | **Tauri 2**                            | `backend/`                                |
| UI                 | **Next.js 16 + React 19 + Tailwind 4** | coss / Base UI; talks to Rust via IPC     |
| IPC types          | **Specta / tauri-specta**              | Generated into `frontend/lib/generated/`  |
| Local store        | **SQLite in Rust** (`rusqlite`)        | One writer, next to the orchestrator      |
| Host logic         | **Rust**                               | Processes, GPU, downloads, jobs           |
| Official manifests | **Bundled files**                      | Install state is the SQLite ledger        |
| Live UI            | Tauri events + Zustand                 | Job progress, gallery inserts, downloads  |
| Inference          | ComfyUI only                           | Official Windows Portable, pinned release |
| Package manager    | **Bun**                                |                                           |

## Data planes

| Plane                  | What it stores                                                                  | Where it lives           | Who reads and writes                            |
| ---------------------- | ------------------------------------------------------------------------------- | ------------------------ | ----------------------------------------------- |
| **Local store**        | Jobs, gallery, model install ledger, runtime installs, download queue, settings | **SQLite owned by Rust** | Rust writes; the UI goes through IPC and events |
| **Official manifests** | Official Blueprint and helper LoRA files, model URLs and hashes                 | **In the repo**, bundled | The app only reads; authors change them by PR   |

The user's **Catalog** is the product set (Not installed / Installed). Official rows come from the Official manifests, Mine rows from `blueprints/user/` and `loras/user/` in the library folder. A row is Installed when every model file it needs is in the install ledger (`model_assets`) and still on disk; there is no separate "installed Blueprint" table. Never copy Official manifests into SQLite as the source of truth.

We don't use an ORM data layer such as ZenStack: this is a single-user desktop app, Rust must write job and download state directly, and the UI gets live updates from Tauri events. Revisit only for a real multi-user cloud product.

### Local store access

- Rust opens SQLite in the library folder and owns the migrations (`backend/src/db/migrate.rs`, versioned SQL with `user_version`) and the writes.
- The UI uses Tauri **commands** for what it starts (list the gallery, queue a job, change a setting).
- Long-running host work **emits typed events** (`jobs://updated`, `downloads://progress`, `gallery://updated`, …), so the UI stays live without polling. See [Coding standards](./coding-standards.md#ipc-contracts-rust--typescript).

### SQLite tables

Tables are machine-local. Catalog Blueprints are not rows here.

- **settings**: key/value, e.g. the GPU vendor and NVIDIA build choice and one-off migration markers. Provider tokens live in the OS credential store; which folder is the library lives in `data-root.json`.
- **jobs**: the GPU queue with status, parameters and order.
- **gallery_items**: outputs, thumbnails, generation metadata and a favourite flag. Blueprint id, prompt, studio tab (`category`), the picture it was made from (`source_id`) and its chat thread (`chat_thread_id`) are read out of the metadata as generated columns, so the gallery filters, pages and counts from indexes. Each saved PNG also carries its metadata in a text chunk, so **Rescan gallery folder** (Settings) can list an image put back from the Recycle Bin with its prompt. A `thumbnail_rev` goes up each time a thumbnail file is written again; the screens put it in the image URL so the webview never shows a stale cached picture.
- **gallery_search**: the FTS5 prompt index, kept in step by triggers.
- **gallery_name_counters**: the highest `{prefix}_{NNNNN}_` number handed out per day folder and prefix, so a gallery file name is never reused.
- **runtime_installs**: the installed ComfyUI: version, path, install state, process status, last start error.
- **download_jobs** / **download_steps**: the Downloads queue and each job's steps, with progress and errors.
- **model_assets**: the install ledger. One row per model file (path under the models folder, URL, size, SHA-256 when checked, completed time), written only after a download passed its checks and was renamed into place.
- **prompts**: the prompt library. One row per prompt and negative pair, on the recent list while `used_at` is set (capped at 200 unsaved rows) and saved while `saved_at` is set.
- **chat_threads** / **chat_messages** / **chat_turn_jobs** / **chat_message_assets**: Chat mode's threads (`db/chat.rs`). Messages form a tree through `parent_id`, so editing or retrying one adds a branch; the thread's `head_message_id` is the branch on screen. Each message lists the Jobs its turn queued and the pictures it shows. Links to `jobs` and `gallery_items` are cleared, never blocking, when those rows are deleted, and deleting a thread keeps its gallery pictures. A thread's files live in `{library}/chat/<thread>/` (`chat/store.rs`): copies of its inputs and masks in `inputs/` ([ADR 0003](../adr/0003-chat-input-storage.md)), never under `gallery/` or `prompt-tools/`. Deleting the thread deletes the folder.

## User Mode and Creator Mode

**User Mode** is a form built from the Blueprint's model family and capabilities, not a frozen per-node UI:

- Prompt and negative prompt (when the model takes one), size, seed, steps, CFG or guidance, sampler and scheduler.
- LoRA stack, ControlNet, style reference and layout boxes where the model family supports them (`recipe::arch_profile`).
- Refine (upscale after generating) with the shared upscalers.
- Batch count (one job per image) and the variations grid.
- Prompt library, style chips and wildcards (`{red|blue}` picks one option per image).
- A start picture for Vary, Edit, inpaint and outpaint; select by name and remove background in the mask editor and gallery.
- **Tools**: Image to Prompt (one to six pictures) and Prompt Enhance, run as ComfyUI jobs on Qwen3.5 9B or 4B through ComfyUI's built-in `TextGenerateV2` node, writing back into the Image studio.

Only the Image tab shows for now. Video and Audio get a tab once a Blueprint of that kind can generate. A Blueprint's `category` and a gallery row's `category` are the same `MediaCategory` enum (`backend/src/media.rs`).

**Chat mode** is being built behind a flag: `chatEnabled()` (`frontend/lib/chat/flag.ts`) is off in every build. In a dev build, run `localStorage.setItem('ogs.chat','1')` in devtools and reload to get the Chat tab, first in the nav. `/chat?thread=<id>` shows the thread rail, the open thread and the image Gallery rail. Chat is a studio tab, not a `MediaCategory`: it works with the Image tab's Blueprints and the image gallery, like Tools.

**Creator Mode**: New blueprint / Edit blueprint picks a model family, fills its model slots (Hugging Face or Civitai links) and defaults, and saves to the Catalog as Mine (`blueprints/user/<id>/` in the library folder). The LoRA Creator does the same for LoRA packs. Promoting a user pack into `content/blueprints/` is a manual copy and PR; the app never writes Official files.

## Blueprints

```
content/blueprints/<id>/
  manifest.json        # arch, flowType, models, defaults, capabilities, license
  thumbnail.png        # optional
```

The manifest format, every field and the shipped packs: [`content/blueprints/README.md`](../../content/blueprints/README.md). Model families, shipped and candidate: [Architecture catalog](./architecture-catalog.md). Adding one: [Adding a model architecture](./adding-model-architectures.md). Every shipped Official Blueprint is compiled and checked in Rust tests (`backend/src/recipe/shipped_tests.rs`).

Install puts files in the shared library, `models/<path>/<filename>` in the library folder, which ComfyUI reads through `extra_model_paths.yaml`. A file counts as installed once it passed its checks and is in the install ledger; readiness is a ledger lookup plus a size check on disk (`model_assets::InstalledModels::file_ready`). Every Official download pins a `sha256`, and its Hugging Face link names a commit rather than `main` (`bun scripts/pin-hashes.mjs` fills both in); a file that doesn't match is deleted and the step fails.

LoRAs and upscalers are shared libraries, not part of a Blueprint's `models[]`:

| Library   | Location                                                                               | Notes                                           |
| --------- | -------------------------------------------------------------------------------------- | ----------------------------------------------- |
| LoRAs     | Mine packs (+ the helper LoRAs in `content/loras/`)                                    | Filtered by LoRA family at generate             |
| Upscalers | `models/upscale_models/` (+ SeedVR2 in `diffusion_models/`, SUPIR in `model_patches/`) | Refine and Upscale: SR / USDU / SeedVR2 / SUPIR |
| Control   | `models/controlnet/`, `models/model_patches/`, …                                       | Pinned catalog in `backend/src/control_models/` |

Install / generate flow:

```
App lists Official manifests
  → user picks a Blueprint → ensure ComfyUI + models (+ managed custom nodes)
  → compile a ComfyUI API graph from arch + Blueprint + live settings
  → POST /prompt to ComfyUI → follow progress → Gallery
```

Install is incremental: files already in the ledger (and ComfyUI, if installed) are skipped.

## ComfyUI runtime

**Windows only.** The app installs the official ComfyUI Windows Portable for the chosen GPU, from one pinned release (`COMFY_PINNED_VERSION` in [`backend/src/pins.rs`](../../backend/src/pins.rs)). The four builds and how the app picks one: [GPU support](./gpu-support.md).

```
Detect GPU (or use the saved vendor) → pinned archive URL + SHA-256
  → download (.7z into a .part file; resumes with Range + If-Range; SHA-256 checked)
  → extract next to the live tree, check it, then swap it into the library's runtimes/comfyui/portable/
       (a junction to a short folder under %USERPROFILE%\.ogs when that path is too deep for pip)
  → write extra_model_paths.yaml → shared models folder
  → start: python_embeded\python.exe -s ComfyUI\main.py
       --listen 127.0.0.1 --port <free port picked for each launch> --disable-auto-launch
  → wait until its HTTP API answers; the runtime_installs row tracks install and process state
```

Why the official portable, and not our own Python environment or Comfy Desktop:

- No system Python, Git or CUDA toolkit needed. It's the same official, relocatable archive end users already trust.
- It fits the orchestrator model: download, extract, supervise a process, talk to its HTTP API.
- Comfy Desktop is itself a launcher; we are the launcher. Community "mega-portables" are too big and drift.
- Updates: a pin bump downloads the new pinned archive and swaps the tree in. The portable's own `update/` scripts never run.

ComfyUI is not bundled in our installer (too large). First-run setup, or the first Blueprint install, downloads it.

Host notes:

- The downloader extracts **`.7z`** in pure Rust (`sevenz-rust2`), with progress from uncompressed bytes.
- The supervisor (`backend/src/comfy/supervisor.rs`) launches `python_embeded\python.exe` directly (not the `.bat` files, which are for humans) and restarts ComfyUI when custom nodes changed.
- A few features need a custom node. The app manages them itself, each pinned to a commit with a checked hash (`MANAGED_NODES` in `pins.rs`): Ultimate SD Upscale, the ControlNet preprocessors and IP-Adapter. Each installs when a feature first needs it (Settings → Storage lists them with an Uninstall each).
- ComfyUI's HTTP API is for the host only. It's never exposed as an in-app node editor.

## Host subsystems (Rust)

| Subsystem          | Where                            | What it does                                                                                                       |
| ------------------ | -------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| GPU detection      | `backend/src/gpu/`               | Windows: WMI + DXGI + `nvidia-smi`; picks the vendor and the NVIDIA build                                          |
| Download Manager   | `backend/src/download_manager/`  | SQLite-backed queue, one worker, one job at a time; pause / resume / cancel; history                               |
| File transfer      | `backend/src/download/`          | `.part` files, `Range` + `If-Range` resume, retries with backoff, SHA-256 checks, error-page rejection             |
| ComfyUI supervisor | `backend/src/comfy/`             | Install, start / stop, health, crash watch, custom nodes, logs                                                     |
| GPU job queue      | `backend/src/gpu_jobs/`          | Generate, upscale, Prompt Tools, select by name and remove background share one ComfyUI, so jobs run one at a time |
| Install ledger     | `backend/src/model_assets.rs`    | One row per installed model file; Blueprint / LoRA / upscaler / Prompt Tools readiness                             |
| Recipe compiler    | `backend/src/recipe/`            | `arch` + Blueprint + settings → ComfyUI API JSON                                                                   |
| Licenses           | `backend/src/catalog_license.rs` | License facts for the built-in catalogs; Blueprint licenses come from their manifests                              |
| Safety checks      | `backend/src/safety/`            | Prompt filter and image check, on Official Blueprints only                                                         |
| Updater            | `backend/src/updater.rs`         | Signed in-app updates for the NSIS build ([Releases](./release-version.md#how-updates-reach-people))               |

A job record (prompt, negative, seed, CFG, Blueprint id, outputs, error, timing, metadata) is saved in SQLite by Rust; the UI listens to Tauri events for live gallery and job status.
