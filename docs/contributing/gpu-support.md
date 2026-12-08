# GPU support

How Open Gen Studio picks the ComfyUI Windows Portable build for the user's graphics card, what Chat mode costs in graphics memory, and what is still untested. The rest of the runtime install is in [How the app is built](./architecture.md#comfyui-runtime).

## The four builds (ComfyUI `v0.46.0`)

The app pins one ComfyUI release (`COMFY_PINNED_VERSION` in [`backend/src/pins.rs`](../../backend/src/pins.rs)) and one archive per GPU build, each with its SHA-256. Never `/latest`.

| Build        | Archive                                    | PyTorch inside                   | For                                                |
| ------------ | ------------------------------------------ | -------------------------------- | -------------------------------------------------- |
| NVIDIA       | `ComfyUI_windows_portable_nvidia.7z`       | CUDA 13.0 (`cu130`), Python 3.13 | NVIDIA RTX 20-series and newer, with a new driver  |
| NVIDIA cu126 | `ComfyUI_windows_portable_nvidia_cu126.7z` | CUDA 12.6 (`cu126`), Python 3.12 | GTX 10-series and older, or a driver below CUDA 13 |
| AMD          | `ComfyUI_windows_portable_amd.7z`          | ROCm 7.2                         | Radeon RX 7000-series and newer (RDNA 3 and up)    |
| Intel        | `ComfyUI_windows_portable_intel.7z`        | XPU                              | Intel Arc (discrete Arc or Core Ultra graphics)    |

No system CUDA, ROCm or Python install is needed: each archive brings its own. The driver only decides which NVIDIA archive to download.

PyPI only has CPU PyTorch for Windows, so a custom node's `torch` line could swap out the portable's GPU build. Every pip run therefore pins `torch`, `torchvision`, `torchaudio` and `numpy` to the versions the portable shipped (`PORTABLE_OWNED_PACKAGES`), installs only the packages a feature names, and checks afterwards that PyTorch still sees the GPU (`backend/src/comfy/pip_guard.rs`).

## How the build is picked

1. **Detect every adapter** (`backend/src/gpu/detect.rs`): WMI and DXGI for every card, `nvidia-smi` for NVIDIA's compute capability, driver and CUDA version. Windows only.
2. **Sort them** (`backend/src/gpu/support.rs`): integrated or discrete, and whether any build can run the card. Cards no build runs on: NVIDIA below compute capability 5.0, AMD before RDNA 3 (RX 6000 and older, Vega, 680M-class APUs) and Intel graphics that aren't Arc (UHD, Iris).
3. **Pick the vendor:**

   | Case                                   | What happens                                                                                    |
   | -------------------------------------- | ----------------------------------------------------------------------------------------------- |
   | One vendor (any number of cards)       | That vendor, no question.                                                                       |
   | A discrete card plus an iGPU (laptops) | The discrete card's vendor, no question.                                                        |
   | Usable discrete cards from two vendors | First-run shows the GPU step to pick one (NVIDIA first; AMD and Intel are marked experimental). |
   | Only cards no build runs on            | The best one is picked, and first-run's Hardware step warns before anything downloads.          |
   | A choice is already saved              | The saved vendor is used. **Settings → Change GPU…** picks again.                               |

   Order is a usable card first, then a discrete card, then NVIDIA (tested) before AMD and Intel. VRAM only picks each vendor's card; it never puts AMD ahead of NVIDIA.

4. **Pick the NVIDIA build** (`backend/src/gpu/portable.rs`): compute capability below 7.5 or a driver below CUDA 13.0 gets **cu126**, anything else the modern build. When the driver's CUDA version can't be read, modern. Settings can force either (`nvidia_portable_override`).
5. **Resolve the download** (`effective_gpu_choice` and `resolve_portable_download` in `backend/src/comfy/install.rs`). Archives are saved as `ComfyUI_windows_portable_{kind}_{version}.7z` (for example `nvidia_cu126`), so two builds never share a path.

The launch command is the same for every vendor: `python_embeded\python.exe -s ComfyUI\main.py …`, no `.bat` file. Add a vendor-specific flag only after testing on real hardware shows it's needed.

The GPU also decides which model files some Blueprints download: int8 files on NVIDIA RTX 20-series and newer, nvfp4 / fp4 files on RTX 50 (`runs_int8_weights`, `runs_fp4_weights` in `gpu/portable.rs`; see `alternatives` in [`content/blueprints/README.md`](../../content/blueprints/README.md#modelsalternatives-optional-official-only)).

## Where it lives

| File                                                                                                    | What it does                                                                                         |
| ------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `backend/src/gpu/detect.rs`                                                                             | Lists adapters (WMI, DXGI, `nvidia-smi`) and merges them into one entry per card                     |
| `backend/src/gpu/support.rs`                                                                            | Integrated vs discrete; flags cards no build can run; which vendor setup should use                  |
| `backend/src/gpu/portable.rs`                                                                           | NVIDIA modern vs cu126, the saved GPU choice, int8 / fp4 file support                                |
| `backend/src/pins.rs`                                                                                   | `COMFY_NVIDIA_PORTABLE`, `COMFY_NVIDIA_CU126_PORTABLE`, `COMFY_AMD_PORTABLE`, `COMFY_INTEL_PORTABLE` |
| `backend/src/comfy/install.rs`                                                                          | `effective_gpu_choice` + `resolve_portable_download`                                                 |
| `backend/src/download_manager/catalog.rs`                                                               | Builds the runtime download from that choice                                                         |
| `frontend/components/dialogs/gpu-vendor-dialog.tsx`, `frontend/components/shell/first-run/gpu-step.tsx` | The vendor picker (first run and Settings)                                                           |
| `frontend/components/settings/settings-gpu-card.tsx`                                                    | Shows the chosen vendor and build; Change GPU…; force modern / cu126                                 |
| Settings keys                                                                                           | `gpu_vendor`, `nvidia_portable_override`, `gpu_nvidia_variant`, `gpu_nvidia_variant_card`            |

## Bumping the ComfyUI pin

Change the version in `comfy_version!` in `pins.rs` and the `sha256` of **all four** archives (the GitHub release lists each asset's digest). Then smoke-test at least the NVIDIA build: a fresh install, ComfyUI starts, one Official Blueprint generates, Prompt Tools runs.

## Chat mode memory

Chat's model and an image model won't share a 16 GB card, so the app keeps one kind on the card at a time and swaps only when needed: back-to-back chat calls keep the chat model loaded, and `/free` runs only when the next Job needs the other kind (`backend/src/gpu_jobs/vram.rs`; [How the app is built](./architecture.md#chat-mode)). These tables record what that costs on each card size, so we know swapping is fast enough and where it is slowest. They cover everything section 8 of the Chat mode spec ([#391](https://github.com/Jamie-Fairweather/open-gen-studio/issues/391)) asks to measure, and [#418](https://github.com/Jamie-Fairweather/open-gen-studio/issues/418) fills them in.

How to measure:

- Use a dev build with Chat on (`localStorage.setItem('ogs.chat','1')`). Time each call from queueing to finish.
- **Cold load:** reboot first, so the model file isn't in the Windows file cache, then time the first chat message. **First call, file cached:** the same with the file already read once since boot.
- **VRAM:** the most the card used (Task Manager's dedicated GPU memory, or `nvidia-smi`).
- **Right after an image Job, no `/free`:** run an image Job, then a chat message with the free skipped, and note whether it runs out of memory and how long it takes. The app always frees between kinds, so this needs a throwaway local build where `needs_free` in `gpu_jobs/vram.rs` returns false for chat after an image Job. It shows whether keeping both models loaded (a later idea) could work on that card; the 4B on 8 GB cards already spills into system memory.
- **Out-of-memory errors:** anything `frontend/lib/explain-error.ts` reads as out of memory, in any run.
- Write the card's name next to its size. Mark a cell you couldn't run "not tested"; "—" is still to measure.

### The chat model

One row per card, model and thinking setting.

| Card  | Model | Thinking          | Cold load    | First call, file cached | VRAM while loaded | Short reply, model loaded | ~9k-token prompt + one full-HD picture | Right after an image Job, no `/free` |
| ----- | ----- | ----------------- | ------------ | ----------------------- | ----------------- | ------------------------- | -------------------------------------- | ------------------------------------ |
| 8 GB  | 4B    | off               | —            | —                       | —                 | —                         | —                                      | —                                    |
| 8 GB  | 4B    | on                | —            | —                       | —                 | —                         | —                                      | —                                    |
| 8 GB  | 9B    | off               | —            | —                       | —                 | —                         | —                                      | —                                    |
| 8 GB  | 9B    | on                | —            | —                       | —                 | —                         | —                                      | —                                    |
| 12 GB | 4B    | off               | —            | —                       | —                 | —                         | —                                      | —                                    |
| 12 GB | 4B    | on                | —            | —                       | —                 | —                         | —                                      | —                                    |
| 12 GB | 9B    | off               | —            | —                       | —                 | —                         | —                                      | —                                    |
| 12 GB | 9B    | on                | —            | —                       | —                 | —                         | —                                      | —                                    |
| 16 GB | 4B    | off               | —            | —                       | —                 | —                         | —                                      | —                                    |
| 16 GB | 4B    | on                | —            | —                       | —                 | —                         | —                                      | —                                    |
| 16 GB | 9B    | off               | —            | —                       | —                 | —                         | —                                      | —                                    |
| 16 GB | 9B    | on                | —            | —                       | —                 | —                         | —                                      | —                                    |
| 16 GB | 9B    | gate (not split)¹ | not measured | 2.6 s                   | ~9.4 GB           | 0.5–0.8 s                 | ~5 s                                   | not measured                         |
| 24 GB | 4B    | off               | —            | —                       | —                 | —                         | —                                      | —                                    |
| 24 GB | 4B    | on                | —            | —                       | —                 | —                         | —                                      | —                                    |
| 24 GB | 9B    | off               | —            | —                       | —                 | —                         | —                                      | —                                    |
| 24 GB | 9B    | on                | —            | —                       | —                 | —                         | —                                      | —                                    |

¹ From the raw-mode gate test ([#392](https://github.com/Jamie-Fairweather/open-gen-studio/issues/392)), 2026-12-06: RTX 4080 SUPER 16 GB, 64 GB of system memory, ComfyUI v0.46.0, `qwen3.5_9b_int8_convrot`, with the model file already in the Windows file cache. The gate didn't keep thinking on and off apart for these timings, so #418 measures both rows again.

### Time per call as the thread grows

Each cell is the time for one chat call, then the peak VRAM, with the chat model already loaded: for example `0.7 s · 9.6 GB`.

| Card  | Model | Thinking | 1 turn, 1 picture | 1 turn, 3 pictures | 5 turns, 1 picture | 5 turns, 3 pictures | 15 turns, 1 picture | 15 turns, 3 pictures |
| ----- | ----- | -------- | ----------------- | ------------------ | ------------------ | ------------------- | ------------------- | -------------------- |
| 8 GB  | 4B    | off      | —                 | —                  | —                  | —                   | —                   | —                    |
| 8 GB  | 4B    | on       | —                 | —                  | —                  | —                   | —                   | —                    |
| 8 GB  | 9B    | off      | —                 | —                  | —                  | —                   | —                   | —                    |
| 8 GB  | 9B    | on       | —                 | —                  | —                  | —                   | —                   | —                    |
| 12 GB | 4B    | off      | —                 | —                  | —                  | —                   | —                   | —                    |
| 12 GB | 4B    | on       | —                 | —                  | —                  | —                   | —                   | —                    |
| 12 GB | 9B    | off      | —                 | —                  | —                  | —                   | —                   | —                    |
| 12 GB | 9B    | on       | —                 | —                  | —                  | —                   | —                   | —                    |
| 16 GB | 4B    | off      | —                 | —                  | —                  | —                   | —                   | —                    |
| 16 GB | 4B    | on       | —                 | —                  | —                  | —                   | —                   | —                    |
| 16 GB | 9B    | off      | —                 | —                  | —                  | —                   | —                   | —                    |
| 16 GB | 9B    | on       | —                 | —                  | —                  | —                   | —                   | —                    |
| 24 GB | 4B    | off      | —                 | —                  | —                  | —                   | —                   | —                    |
| 24 GB | 4B    | on       | —                 | —                  | —                  | —                   | —                   | —                    |
| 24 GB | 9B    | off      | —                 | —                  | —                  | —                   | —                   | —                    |
| 24 GB | 9B    | on       | —                 | —                  | —                  | —                   | —                   | —                    |

### Image models after the chat model

The time to load each model again after a chat call freed the card, from queueing to the first step. These don't depend on the chat model, so there is one row per card.

| Card  | `flux2-klein-4b` (Edit) | `qwen-image-edit-2511` (Edit) | SeedVR2 3B (optional restore upscaler) |
| ----- | ----------------------- | ----------------------------- | -------------------------------------- |
| 8 GB  | —                       | —                             | —                                      |
| 12 GB | —                       | —                             | —                                      |
| 16 GB | —                       | —                             | —                                      |
| 24 GB | —                       | —                             | —                                      |

### The whole script: generate → edit → edit → inpaint

One thread, four messages, timed from the first message to the last picture. **Swap every call** is the baseline: the chat model and the image model are freed around every call, as Prompt Tools does today (on the 16 GB reference PC with the 9B and thinking on, one Prompt Enhance takes 20–32 s and one Image to Prompt 13–21 s, mostly loading).

| Card  | Model | Thinking | Swap only when needed | Swap every call (baseline) | Out-of-memory errors |
| ----- | ----- | -------- | --------------------- | -------------------------- | -------------------- |
| 8 GB  | 4B    | off      | —                     | —                          | —                    |
| 8 GB  | 4B    | on       | —                     | —                          | —                    |
| 8 GB  | 9B    | off      | —                     | —                          | —                    |
| 8 GB  | 9B    | on       | —                     | —                          | —                    |
| 12 GB | 4B    | off      | —                     | —                          | —                    |
| 12 GB | 4B    | on       | —                     | —                          | —                    |
| 12 GB | 9B    | off      | —                     | —                          | —                    |
| 12 GB | 9B    | on       | —                     | —                          | —                    |
| 16 GB | 4B    | off      | —                     | —                          | —                    |
| 16 GB | 4B    | on       | —                     | —                          | —                    |
| 16 GB | 9B    | off      | —                     | —                          | —                    |
| 16 GB | 9B    | on       | —                     | —                          | —                    |
| 24 GB | 4B    | off      | —                     | —                          | —                    |
| 24 GB | 4B    | on       | —                     | —                          | —                    |
| 24 GB | 9B    | off      | —                     | —                          | —                    |
| 24 GB | 9B    | on       | —                     | —                          | —                    |

Keep untouched areas on a 2 MP original, on the reference PC (`cargo test --release -- --ignored keep_untouched_timing --nocapture` in `backend/`; the target is under 1 s): —

## Still open

- **AMD and Intel haven't been tested on real cards.** The builds, detection and picker are done; what's missing is someone running a fresh install, an Official Blueprint and Prompt Tools on a supported Radeon and an Arc card. Until then the picker marks them experimental and the README says so. Custom nodes and features that assume CUDA may need turning off on those builds.
- **The cu126 cut-off** (compute 7.5 / CUDA 13.0) follows ComfyUI's notes for this release; it hasn't been checked on a real older-driver machine.
- **VRAM guidance per vendor**: none yet beyond the shared minimums.
