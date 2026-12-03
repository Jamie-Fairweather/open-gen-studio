# Open Gen Studio: full audit

**Date:** 2026-12-03
**Branch:** `t3/full-app-audit-1` (from `dev`, at commit `fc4de64`)
**Scope:** the whole app: Rust host, ComfyUI runtime, downloads, the generate pipeline, the Blueprint compiler, the frontend store, every screen, security, build and release.

## The short version

The app works on the happy path. One NVIDIA PC, a fresh install, type a prompt, get a picture. It looks polished, and several parts are built with real care. The weak spots are what happens when something goes wrong or happens twice: a failed start, a dropped download, a second launch, a pause at the wrong moment, a data-folder move that fails halfway. Those paths often leave the app stuck, lose the user's work, or quietly do the wrong thing. One problem is already live: every new ComfyUI install right now ends with a CPU-only PyTorch, so image generation breaks. I confirmed this on this machine. Under the hood, the same few causes keep coming back:

- **"Is it installed?" and "what state is this job in?" are kept in several places that drift apart.** Jobs, downloads, runtime status and install state each live in two to five places.
- **Slow work runs on the window's main thread**, so the app freezes.
- **Messages between the Rust side and the screen are loose text**, not checked types.
- **Very little of the risky backend code has tests.** On Windows, the only platform you ship, the Rust tests can't even run.

Fix the short list below first. Most of the rest are smaller versions of the same few problems.

> **Words used in this report.** _Host_ or _backend_: the Rust part of the app. _Frontend_: the screens (React). _IPC_: a message between those two. _Main thread_: the one thread that draws the window; anything slow on it freezes the app. _Lane_: the single GPU job slot. _Race_: two things happening in the wrong order by bad luck. _Store_: the frontend's in-memory state. _Junction_: a Windows folder shortcut.

---

## 1. Fix these first

| #   | Problem                                                                                                                             | Why first                                                                | IDs                                                                   |
| --- | ----------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | --------------------------------------------------------------------- |
| 1   | Every ComfyUI install runs `pip install --upgrade` over a list that includes plain `torch`, which swaps the CUDA build for CPU-only | It is already breaking generation for new installs. Confirmed on this PC | [GAPFILE-3, SEC-15](#gapfile-3)                                       |
| 2   | A failed data-folder move leaves the library split across two drives, and the app opens a new empty database                        | Looks exactly like total data loss                                       | [COMFY-1, E2E-1, COMFY-2](#comfy-1)                                   |
| 3   | "Pause everything" before a move doesn't wait for workers to stop                                                                   | This is what _causes_ the failed move above                              | [E2E-2, COMFY-15, GEN-19, IPC-3](#e2e-2)                              |
| 4   | No single-instance guard: a second launch re-runs the first copy's jobs and downloads                                               | Corrupts model files; easy to trigger with a double-click                | [GAPFILE-1, GAPCLASS-1](#gapfile-1)                                   |
| 5   | One failed ComfyUI start marks it "error", which brings back the setup wizard and forces a reinstall                                | Locks a working user out of their studio                                 | [COMFY-6, INSTALL-1, UX-1, E2E-6](#comfy-6)                           |
| 6   | ComfyUI restarts by itself during any download, even after the user pressed Stop                                                    | The Stop button doesn't stick; VRAM is taken back                        | [IPC-2, STORE-4](#ipc-2)                                              |
| 7   | Half-downloaded or cancelled files count as "Installed" and can't be re-downloaded                                                  | Broken models with no way to fix them in the app                         | [DL-3, BP-10, E2E-5, SEC-16, DL-15](#dl-3)                            |
| 8   | At launch, the saved session (prompt, LoRAs, settings) is overwritten with blanks before it is read                                 | "Restore where I left off" basically never works                         | [STORE-1](#store-1)                                                   |
| 9   | Deleting a gallery image is one hover click, permanent, with no confirm or undo                                                     | Permanent loss of the user's work                                        | [WORK-3, UX-2, VIS-1](#work-3)                                        |
| 10  | Ultimate SD Upscale on Flux.2 / Ideogram 4 redraws every tile from pure noise                                                       | Feature is fully broken on two models                                    | [RECIPE-1](#recipe-1)                                                 |
| 11  | Image-to-Prompt "Structured" / "JSON" output silently drops pose, clothing, composition, text                                       | Quietly worse prompts every time                                         | [TOOLS-1](#tools-1)                                                   |
| 12  | Port 8188 is fixed and never checked, so a user's own ComfyUI gets used by accident                                                 | Very common for people coming from ComfyUI                               | [COMFY-5, SEC-8, E2E-29](#comfy-5)                                    |
| 13  | A saved GPU vendor forces the newest NVIDIA build, even on older cards and drivers                                                  | GTX 10-series users get a 2 GB download that can't run                   | [COMFY-9](#comfy-9)                                                   |
| 14  | Slow work (torch probe, network checks, GPU probes) runs on the main thread                                                         | The window freezes on every launch                                       | [COMFY-4, DL-10, GEN-12, BP-1, IPC-1, E2E-7, SEC-21, SHELL-3](#ipc-1) |
| 15  | An unreachable data folder or a failed DB upgrade makes the app exit silently at launch                                             | No message, no recovery, no log                                          | [COMFY-3, BP-8](#comfy-3)                                             |

Close runners-up: the CivitAI API key leaking into saved error messages ([DL-1](#dl-1)), Rust tests that never run on Windows ([BUILD-2](#build-2)), and saving a new Blueprint silently overwriting an old one with the same name ([BP-4](#bp-4)).

---

## 2. Scorecard

| Area                                                         | Grade  | Verdict                                                                                                                                                   |
| ------------------------------------------------------------ | ------ | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| ComfyUI runtime, GPU detection, paths, data-folder move      | **D**  | Happy path works; almost every failure path is unsafe or gets stuck. The data-folder move has no rollback.                                                |
| Downloads engine, providers, secrets                         | **C−** | Good hardening on top, but partial files count as installed, the CivitAI key leaks, and pause/cancel only half work.                                      |
| Generate pipeline, job queue, gallery DB                     | **C**  | Careful in spots (lane guard, gallery numbering). Job state lives in 4–5 places and races at the edges.                                                   |
| Blueprint compiler and shipped manifests                     | **C+** | Node names are right and the Ideogram graph matches the official template. One feature is broken (USDU guider), and Illustrious v-pred is easy to misuse. |
| Blueprints CRUD, Creator backend, Prompt Tools, DB, settings | **C**  | Works, but readiness has three definitions, migrations aren't safe, and saves can overwrite.                                                              |
| Frontend store, startup, event listeners                     | **C**  | Pure planners are good. Startup ordering is fragile, and the saved session gets wiped.                                                                    |
| Image workspace UI                                           | **C**  | Looks good. Wrong default sizes, one-click delete, and the gallery won't scale to thousands of images.                                                    |
| First-run, catalog install, downloads UI                     | **C−** | Clear wizard, but it comes back at the wrong times, swallows errors and has no disk or VRAM checks.                                                       |
| Job queue UI and Prompt Tools                                | **C**  | Clean components. Wrong output parsing, "Auto" target never works, and tool events go to the wrong place.                                                 |
| Creator, Settings, app shell                                 | **C**  | Tidy, but saves rebuild manifests from scratch, there is no input validation, and window/a11y gaps.                                                       |
| Security and privacy                                         | **C−** | The keyring work is good. Path checks miss Windows forms, there is no CSP, a key leaks into errors, and nothing is checksummed.                           |
| Frontend–backend contract                                    | **C**  | Commands are typed. Events are untyped strings, there are dead commands, and state drifts between the two sides.                                          |
| Product UX and missing features                              | **C**  | The core loop is pleasant. The studio loop is missing img2img, batch, search, shortcuts and export.                                                       |
| Visual design and accessibility                              | **C**  | Tokens match the design doc. Custom widgets miss focus and labels, and the code has drifted from DESIGN.md.                                               |
| Build, tests, packaging, release                             | **D**  | Checks look green but check less than they claim. No CI, Rust tests can't run, `ipc:check` can't pass.                                                    |
| End-to-end journeys                                          | **D+** | Restarts, failures and concurrency break the joins between the two halves of the app.                                                                     |
| Gap critic: by file                                          | **D**  | The "plumbing" files nobody read held the worst live bug (torch) and a data-loss bug.                                                                     |
| Gap critic: by issue class                                   | **D**  | No single-instance guard, no error boundary, unsafe upgrades, and uninstall leaves everything behind.                                                     |
| Gap critic: architecture                                     | **C−** | A few missing design pieces (install ledger, one job owner, typed statuses) explain dozens of bugs.                                                       |

---

## 3. How the app is built

**In plain words.** The app has two halves. The **Rust host** (`backend/`) runs everything heavy. It keeps a SQLite database of jobs, gallery items, downloads and settings. It downloads and unpacks a ready-made Windows copy of ComfyUI ("the portable", about 2 GB), starts it as a hidden child process on port 8188, and talks to it over HTTP and a websocket. It turns a Blueprint (a JSON "recipe card" naming a model architecture, the model files and the defaults) into a ComfyUI node graph using a hand-written builder per architecture (`backend/src/recipe/arch/*.rs`). It runs downloads one at a time through a queue saved in SQLite (the Download Manager), and runs GPU work one job at a time through an in-memory "lane" (`comfy_queue.rs`). The **frontend** (`frontend/`) is a Next.js app exported as static files and shown in the Tauri window. All state lives in one zustand store split into nine "slices". The frontend calls about 86 typed Rust commands, and the host pushes back about 21 kinds of events (`jobs://progress`, `downloads://manager`, and so on).

**What is good.**

- The **Download Manager** is the best-designed part. One worker thread, jobs and steps saved in SQLite with an order, and resume after a restart. It is the template the rest should copy.
- **Pure "planner" functions** on the frontend (`lib/generate-lane`, `lib/first-run`, `lib/catalog-install`) are small, readable and well tested.
- **Commands are typed end to end** through tauri-specta, and the architecture list (`RecipeArch`) comes from Rust, so it can't drift.
- **Version pinning** of ComfyUI and custom nodes to exact releases and commits, all in one file (`pins.rs`).
- **Tokens live in the OS keyring** and are kept out of stored URLs.
- The **recipe compiler's node names and inputs** match real ComfyUI and the official templates.

**What is over-built.**

- About 20 IPC commands are never called (the whole "Creator ComfyUI window" bridge, `download_url`, `create_job`, `add_gallery_item`, old `install_*` commands). They still sit in the permission list, and some can write or delete files.
- The "engine" idea is generic in name only. ComfyUI is hard-coded in 46 places.
- Video and Audio tabs ship with nothing behind them.
- Around 30 unused UI kit components and two unused dependencies.
- Two installer engines exist side by side: the old per-kind installers and the Download Manager.

**What is fragile.**

1. **State lives in many places.** A job's state sits in the database, the in-memory lane, two "cancelled"/"paused" sets, an "active" set, and the frontend store, all kept in step by hand. Runtime status is a loose text field where "error" means both "install broken" and "last start failed", and "installing" is never written at all. "Is this model installed?" is guessed from file sizes four different ways instead of being recorded when a download finishes. Most race bugs in this report come from here.
2. **Main-thread blocking.** 82 of 86 commands are plain synchronous functions. Tauri 2 runs those on the window's main thread, so torch probes, network checks and GPU probes freeze the window.
3. **Loose text contracts.** Statuses, job kinds, progress stages and even control flow (`Err("paused")`) are bare strings matched on both sides. Events are mostly hand-built JSON. A typo or rename breaks things silently.
4. **Failure paths aren't transactional.** The data-folder move, downloads (written straight to the final file name), uninstall and reinstall can all stop halfway and leave a mess.
5. **Copy-pasted orchestration.** "Make sure ComfyUI is running" exists three or four times. Worker spawning is copied between `commands/*` and `job_spawn.rs`. Fixes land in one copy and not the others, which is why generate has no crash guard while Prompt Tools does.
6. **Hard to test.** Almost every backend function takes the Tauri app handle and reaches into global state, so the queue, download and data-move logic can't be unit-tested. In practice it isn't tested at all.

**The honest assessment:** the overall shape (Rust host, supervised ComfyUI, typed commands, Blueprint compiler, one store) is sensible for this product. The problems aren't "wrong framework". They are a handful of missing pieces:

- one owner for job state, like the download worker already is
- an install ledger in SQLite
- typed status enums and typed events
- moving blocking work off the main thread
- making file operations safe to interrupt

Add those and a large share of the bugs below go away together.

---

## 4. Bugs

Tags: **✔ verified** = confirmed by an independent check. **~ likely** = the code path is real, but whether it fires depends on timing or runtime behaviour. Severities are after verification (some were lowered). Items found by several reviewers are merged and list every ID.

### 4.1 Critical

<a id="gapfile-3"></a>

#### GAPFILE-3, SEC-15: every ComfyUI install "upgrades" torch to a CPU-only build · ✔ verified (seen on this PC)

- **Where:** [backend/src/prompt_tools/ensure.rs:334](../../backend/src/prompt_tools/ensure.rs#L334), [backend/src/download_manager/steps.rs:332](../../backend/src/download_manager/steps.rs#L332), [backend/src/comfy/install.rs:326](../../backend/src/comfy/install.rs#L326), [backend/src/upscale/nodes.rs:119](../../backend/src/upscale/nodes.rs#L119)
- **What happens:** The last step of _every_ runtime install also installs Prompt Tools' Python packages. It runs `pip install --upgrade "transformers>=4.57.0" -r requirements.txt`, using ComfyUI-QwenVL's requirements file. That file lists plain `torch`, `numpy`, `Pillow`, `transformers` and so on. `--upgrade` applies to every line. On Windows, PyPI only has CPU builds of torch, and PyPI now has a torch newer than the portable's CUDA build, so pip replaces `torch+cu130` with CPU torch. In the Dev data folder on this PC, `torch/version.py` reads `2.15.0+cpu` (cuda `None`), and its ComfyUI log ends with `Torch not compiled with CUDA enabled`. SUPIR's requirements are installed the same way, also unpinned. A marker file then stops the step from ever checking again.
- **Why it matters:** Every new install or Reinstall right now ends with ComfyUI unable to start. That hits every user, not only Prompt Tools users. Reinstall repeats the same pip call, so it can't fix it.
- **Fix:** Drop `--upgrade`. Filter `torch`, `torchvision`, `torchaudio` and `numpy` out of any third-party requirements, or pass a constraints file pinned to the portable's versions. After pip runs, check `torch.cuda.is_available()` and fail loudly. Make optional packs install only when the feature is first used (see [GAPARCH-1](#gaparch-1)). Ship a constraints or lock file per ComfyUI pin, and store its hash in the marker so a change forces a re-check.

### 4.2 High

<a id="comfy-1"></a>

#### COMFY-1, E2E-1, COMFY-2: a failed data-folder move splits the library and opens an empty database · ✔ verified

- **Where:** [backend/src/app_paths.rs:39](../../backend/src/app_paths.rs#L39), [app_paths.rs:345](../../backend/src/app_paths.rs#L345), [app_paths.rs:286](../../backend/src/app_paths.rs#L286), [backend/src/commands/data_dir.rs:245](../../backend/src/commands/data_dir.rs#L245), [data_dir.rs:263](../../backend/src/commands/data_dir.rs#L263), [backend/src/db/mod.rs:31](../../backend/src/db/mod.rs#L31)
- **What happens:** The move goes one top-level folder at a time, database first, with no undo. If a later folder fails (a locked file, a full disk, a path that is too long), the DB and some folders are already at the new place, but the pointer file still names the old place. The error handler then reopens the DB at the _old_ root, where `Db::open` quietly creates a new empty one. A retry is refused because the target "already has Open Gen Studio data". The fallback move (`move_entry`) also copies and then deletes after _any_ rename error, not just a cross-drive one. A locked file stops the delete halfway, so the source is left half-deleted.
- **Why it matters:** The user sees an empty gallery, no runtime, no jobs, and the first-run wizard. To them it is total data loss. Nothing is actually deleted, but only a manual fix brings it back.
- **Fix:** Copy everything first and verify it. Write the pointer atomically. Delete the source last. On failure, delete the partial target and leave the source alone. Never create a fresh DB in the error path. Only fall back to copy+delete on `ERROR_NOT_SAME_DEVICE`.

<a id="e2e-2"></a>

#### E2E-2, COMFY-15, GEN-19, IPC-3: "pause everything" before a move doesn't wait for anything to stop · ✔ verified

- **Where:** [backend/src/commands/data_dir.rs:13](../../backend/src/commands/data_dir.rs#L13), [data_dir.rs:85](../../backend/src/commands/data_dir.rs#L85), [data_dir.rs:118](../../backend/src/commands/data_dir.rs#L118), [backend/src/commands/prompt_tools.rs:76](../../backend/src/commands/prompt_tools.rs#L76), [backend/src/comfy/process.rs:18](../../backend/src/comfy/process.rs#L18), [backend/src/commands/runtime.rs:86](../../backend/src/commands/runtime.rs#L86)
- **What happens:**
  - The wait only watches generate jobs. After 8 seconds it _clears_ that list and carries on.
  - Prompt Tools workers are never tracked at all.
  - Downloads are only asked to pause; nothing waits for them to let go of their files.
  - A worker in the middle of ComfyUI's slow start-up checks can start a _new_ ComfyUI from the folder being moved. So can the frontend's auto-start: `start_comfyui` never checks "move in progress".
  - If the move fails, nothing un-pauses. The queue and downloads stay silently paused.
- **Why it matters:** Open files are exactly what make the move above fail. A half-written model can also be copied across.
- **Fix:** Track every worker kind, make pause something a worker confirms, hold a "relocating" gate that `comfy::start` and the download worker both respect, abort instead of carrying on if workers don't stop, and resume what was paused when the move fails.

<a id="comfy-3"></a>

#### COMFY-3, BP-8: startup database problems make the app exit with no message · ✔ verified

- **Where:** [backend/src/lib.rs:104](../../backend/src/lib.rs#L104), [lib.rs:187](../../backend/src/lib.rs#L187), [backend/src/app_paths.rs:217](../../backend/src/app_paths.rs#L217), [backend/src/db/mod.rs:32](../../backend/src/db/mod.rs#L32), [backend/src/db/migrate.rs:10](../../backend/src/db/migrate.rs#L10)
- **What happens:** Any of these fails at startup and ends in `.expect(...)`, a crash with no window and no log (release builds have no logger, see [COMFY-22](#comfy-22)):
  - the library was moved to a USB or network drive that isn't attached right now
  - an upgrade step was interrupted halfway; the migrations aren't in a transaction, so the next launch fails with "table already exists"
  - the DB was written by a newer version of the app
    If the drive is there but the folder was deleted, the app quietly makes a new empty library instead.
- **Why it matters:** The app does nothing when clicked. The only fix is hand-editing `data-root.json`.
- **Fix:** Wrap each migration (DDL plus `user_version`) in a transaction. Refuse a newer DB with a clear message. On any setup error, show a native dialog (`rfd` is already a dependency) offering Retry / Use default folder / Choose folder.

<a id="gapfile-1"></a>

#### GAPFILE-1, GAPCLASS-1: no single-instance guard, so a second launch fights the first · ✔ verified

- **Where:** [backend/src/lib.rs:71](../../backend/src/lib.rs#L71), [lib.rs:115](../../backend/src/lib.rs#L115), [lib.rs:126](../../backend/src/lib.rs#L126), [backend/src/download_manager/worker.rs:134](../../backend/src/download_manager/worker.rs#L134), [backend/src/db/downloads.rs:241](../../backend/src/db/downloads.rs#L241), [backend/src/job_spawn.rs:415](../../backend/src/job_spawn.rs#L415)
- **What happens:** Launch the app again (easy while the splash is up) and a second full copy starts on the same database and folders. Its startup recovery assumes it is alone:
  - it sets the first copy's running jobs back to "queued" and runs them again
  - it resets running downloads and resumes them into the _same_ file the first copy is writing
  - it wipes the live-preview folder
    Closing either window kills the shared ComfyUI.
- **Why it matters:** Corrupt multi-GB model files, duplicate GPU work and duplicate gallery images. All from a double-click.
- **Fix:** Add `tauri-plugin-single-instance` as the first plugin and focus the existing window. Make the data-move relaunch release it first. Also set a SQLite `busy_timeout`.

<a id="comfy-5"></a>

#### COMFY-5, SEC-8, E2E-29: port 8188 is fixed, and any server on it is trusted as "our" ComfyUI · ✔ verified

- **Where:** [backend/src/comfy/paths.rs:15](../../backend/src/comfy/paths.rs#L15), [backend/src/comfy/process.rs:227](../../backend/src/comfy/process.rs#L227), [process.rs:283](../../backend/src/comfy/process.rs#L283), [backend/src/generate/run.rs:153](../../backend/src/generate/run.rs#L153), [backend/src/prompt_tools/ensure.rs:397](../../backend/src/prompt_tools/ensure.rs#L397), [backend/src/commands/runtime.rs:200](../../backend/src/commands/runtime.rs#L200)
- **What happens:** "Healthy" just means something on 8188 answered `/system_stats`. If the user's own ComfyUI is already running (the default port for every ComfyUI install), jobs, prompts and uploaded photos go to _that_ one, with its own models and nodes. Our own copy fails to bind but is still marked "running". The status display then flips back and forth. Dev and release builds also share the port.
- **Why it matters:** The target audience is people coming from ComfyUI, and they often leave it open. They get confusing missing-node or missing-model errors, and their work goes to a different install.
- **Fix:** Pick a free port at start and store it. Confirm the server is ours (a token or the install path in `/system_stats` argv). Check the child process is alive _before_ trusting health.

<a id="comfy-6"></a>

#### COMFY-6, INSTALL-1, UX-1, E2E-6: one failed start brings back the setup wizard and forces a full reinstall · ✔ verified

- **Where:** [backend/src/commands/runtime.rs:144](../../backend/src/commands/runtime.rs#L144), [runtime.rs:43](../../backend/src/commands/runtime.rs#L43), [backend/src/commands/generate.rs:28](../../backend/src/commands/generate.rs#L28), [backend/src/job_spawn.rs:61](../../backend/src/job_spawn.rs#L61), [frontend/lib/first-run/helpers.ts:97](../../frontend/lib/first-run/helpers.ts#L97), [frontend/components/shell/onboarding-overlay.tsx:144](../../frontend/components/shell/onboarding-overlay.tsx#L144), [onboarding-overlay.tsx:588](../../frontend/components/shell/onboarding-overlay.tsx#L588), [frontend/components/studio/slices/runtime.ts:117](../../frontend/components/studio/slices/runtime.ts#L117)
- **What happens:** If ComfyUI takes more than 90 s to become healthy (the code's own comment says cold starts on VMs can take over 2 minutes), crashes once, or a stale health thread fires after a Stop/Start, the status becomes "error". "error" is also the "install failed" status. Then:
  - generate, Prompt Tools and Start are all refused
  - the first-run wizard checks this live, so it covers the studio mid-session with "Install failed" and a Retry button that _force_-reinstalls
  - on the next launch, "error" counts as "needs install", so a reinstall is queued automatically
  - the old health thread can also call `comfy::stop` and kill a newer process
- **Why it matters:** A short start hiccup costs the user their studio and a multi-minute reinstall. It may also throw away custom nodes ([GAPFILE-2](#gapfile-2)).
- **Fix:** Keep install state separate from process state (`installed` + `last_start_error`). Only real install failures should gate the studio or trigger reinstall. Give each start a token so stale health threads do nothing. Show the wizard only until first-run has been completed once; after that, show a "Start again / View log" banner.

<a id="ipc-2"></a>

#### IPC-2, STORE-4: ComfyUI restarts by itself during any download, even after Stop · ✔ verified

- **Where:** [frontend/components/studio/bootstrap/host-listeners-download.ts:40](../../frontend/components/studio/bootstrap/host-listeners-download.ts#L40), [frontend/components/studio/slices/runtime.ts:46](../../frontend/components/studio/slices/runtime.ts#L46), [runtime.ts:173](../../frontend/components/studio/slices/runtime.ts#L173), [backend/src/commands/runtime.rs:182](../../backend/src/commands/runtime.rs#L182), [backend/src/download_manager/steps.rs:145](../../backend/src/download_manager/steps.rs#L145)
- **What happens:** Every download snapshot (one every 800 ms while anything downloads) calls `maybeAutoStartComfy()`. That only checks `status === "ready"`, and Stop _sets_ "ready". If start fails right away, it retries on every snapshot and shows a new error toast each time.
- **Why it matters:** A user who stops ComfyUI to free VRAM for a game or another tool gets it back within a second. Each restart also freezes the window ([IPC-1](#ipc-1)).
- **Fix:** Warm-start once: at launch, and when a runtime install finishes. Remember "user stopped it". Add a single-flight guard and backoff to `handleStartComfy`.

<a id="comfy-7"></a>

#### COMFY-7: on long-path (old MSIX) installs, Reinstall deletes the fresh copy and keeps the old one · ✔ verified

- **Where:** [backend/src/comfy/paths.rs:263](../../backend/src/comfy/paths.rs#L263), [paths.rs:287](../../backend/src/comfy/paths.rs#L287), [paths.rs:349](../../backend/src/comfy/paths.rs#L349), [backend/src/comfy/install.rs:159](../../backend/src/comfy/install.rs#L159), [install.rs:226](../../backend/src/comfy/install.rs#L226)
- **What happens:** When the path is too long for pip, the portable is moved to `%USERPROFILE%\.ogs\cui` with a junction left behind. A reinstall deletes only the junction, unpacks a fresh copy, then finds the old `.ogs\cui`. It deletes the fresh copy and points the junction back at the old one, without checking the version.
- **Why it matters:** These users stay on the old ComfyUI forever. Every launch re-downloads and re-unpacks 2 GB and throws it away. Reinstall can't repair anything.
- **Fix:** Only reuse `.ogs\cui` if its version marker matches; otherwise replace it. Better: unpack straight into the short path when one is needed.

<a id="comfy-9"></a>

#### COMFY-9: a saved GPU vendor forces the newest NVIDIA build on older cards and drivers · ✔ verified

- **Where:** [backend/src/comfy/install.rs:46](../../backend/src/comfy/install.rs#L46), [frontend/components/studio/bootstrap/startup-hydrate.ts:263](../../frontend/components/studio/bootstrap/startup-hydrate.ts#L263), [backend/src/gpu/portable.rs:9](../../backend/src/gpu/portable.rs#L9)
- **What happens:** The frontend saves `gpu_vendor` automatically on first launch. Once it is saved, the backend skips detection and defaults NVIDIA to the CUDA 13 ("modern") build. The rule that picks the cu126 build for older cards (compute capability under 7.5) or older drivers never runs. Settings still shows "cu126" as in effect.
- **Why it matters:** GTX 10-series users, or anyone on an older driver, download 2 GB that fails at start with "no kernel image" or "driver too old".
- **Fix:** Save the detected NVIDIA variant next to the vendor (or re-probe when it is unknown). Show the variant actually installed.

<a id="dl-3"></a>

#### DL-3, BP-10, E2E-5, SEC-16, DL-15: half-downloaded and cancelled files count as Installed · ✔ verified

- **Where:** [backend/src/download/transfer.rs:104](../../backend/src/download/transfer.rs#L104), [backend/src/download/local.rs:9](../../backend/src/download/local.rs#L9), [local.rs:50](../../backend/src/download/local.rs#L50), [backend/src/loras/catalog.rs:94](../../backend/src/loras/catalog.rs#L94), [backend/src/upscale/catalog.rs:123](../../backend/src/upscale/catalog.rs#L123), [backend/src/upscale/install.rs:54](../../backend/src/upscale/install.rs#L54), [backend/src/blueprints/install.rs:243](../../backend/src/blueprints/install.rs#L243), [backend/src/download_manager/steps.rs:81](../../backend/src/download_manager/steps.rs#L81), [backend/src/download_manager/api.rs:108](../../backend/src/download_manager/api.rs#L108)
- **What happens:** Downloads write straight to the final file name; there is no `.part` file. Pause, cancel, a dropped connection or a closed app leaves a partial file in place. The readiness checks for LoRAs, upscalers and the SUPIR SDXL companion, and for Blueprints when the size cache misses, only look at the file header. The code's own comment says "truncated safetensors still pass". Non-safetensors files (`.pth`, `.7z`, `.gguf`) pass if they aren't HTML. The download step also treats a file as complete when it can't get the remote size (offline). After that, Install answers "Already installed".
- **Why it matters:** The model shows as Installed, then fails inside ComfyUI with a cryptic load error. There is no in-app way to re-download it (no force option for LoRAs and upscalers).
- **Fix:** Download to `<name>.part` and rename only after size and hash checks pass. Treat only the final name as installed. Skip a download only when the remote size is known and matches.

<a id="store-1"></a>

#### STORE-1: at launch, the saved session is overwritten with blank values before it is read · ✔ verified

- **Where:** [frontend/components/studio/bootstrap/studio-bootstrap.tsx:54](../../frontend/components/studio/bootstrap/studio-bootstrap.tsx#L54), [frontend/components/studio/slices/session-persist.ts:96](../../frontend/components/studio/slices/session-persist.ts#L96), [frontend/components/studio/bootstrap/startup-hydrate.ts:104](../../frontend/components/studio/bootstrap/startup-hydrate.ts#L104), [frontend/lib/blueprint-session/state.ts:34](../../frontend/lib/blueprint-session/state.ts#L34)
- **What happens:** The "save tools session on route change" effect runs on mount _before_ the effect that loads settings. The "don't save yet" gate only covers the image page, so this write saves the whole session with an empty prompt, no LoRAs, no settings and no Tools drafts. The read comes after it (both run in order on the main thread), so it reads back the blanks.
- **Why it matters:** "Restore where I left off" (prompt, seed, steps, LoRAs, upscale, Tools drafts, last Tools page) almost never works. The existing test checks that the flush _is_ called.
- **Fix:** Don't save anything until settings have loaded (a `sessionLoaded` flag). Add a test that mounts with a stored session and checks no write happens before the read.

<a id="recipe-1"></a>

#### RECIPE-1: Ultimate SD Upscale on Flux.2 and Ideogram 4 redraws every tile from pure noise · ✔ verified

- **Where:** [backend/src/recipe/upscale_tail.rs:157](../../backend/src/recipe/upscale_tail.rs#L157), [backend/src/recipe/arch/flux2.rs:100](../../backend/src/recipe/arch/flux2.rs#L100), [backend/src/recipe/arch/ideogram4.rs:193](../../backend/src/recipe/arch/ideogram4.rs#L193), [backend/src/recipe/tests.rs:557](../../backend/src/recipe/tests.rs#L557)
- **What happens:** For these two models, the upscaler is fed the base image's _full_ noise schedule, which starts at sigma 1.0 (pure noise for flow models). The denoise and steps values are worked out but never used on this path. The UI also hides those sliders for these models.
- **Why it matters:** "Refine + Ultimate SD Upscale" on Flux.2 Dev or Ideogram 4 produces a large image made of unrelated hallucinated tiles, after a long GPU run. The tests check the wrong graph, so the bug is locked in.
- **Fix:** Add a second scheduler at upscale steps plus `SplitSigmasDenoise(denoise)` and pass the low half. Show the slider again. Test the sigma values, not just node names.

<a id="tools-1"></a>

#### TOOLS-1: Image-to-Prompt "Structured" and "JSON" output loses pose, clothing, composition and text · ✔ verified

- **Where:** [frontend/lib/prompt-tools.ts:61](../../frontend/lib/prompt-tools.ts#L61), [prompt-tools.ts:101](../../frontend/lib/prompt-tools.ts#L101), [prompt-tools.ts:130](../../frontend/lib/prompt-tools.ts#L130), [frontend/components/studio/slices/tools.ts:126](../../frontend/components/studio/slices/tools.ts#L126), [backend/src/prompt_tools/prompts.rs:87](../../backend/src/prompt_tools/prompts.rs#L87), [frontend/components/tools/image-to-prompt-panel.tsx:335](../../frontend/components/tools/image-to-prompt-panel.tsx#L335)
- **What happens:** The backend asks the model for 12 sections (Medium, Subject, Pose, Clothing, Composition, … Text, Details). The frontend only knows 8 (and adds "Mood", which isn't asked for). In JSON mode it looks for `camera` instead of `camera_shot`. As soon as one field parses, Copy and "Use in Studio" send only those 8 fields, and the raw text is hidden.
- **Why it matters:** The modes picked for faithful recreation quietly give worse prompts every time.
- **Fix:** Use one shared label list (export it from Rust) or have the backend return parsed sections. Until then, keep the raw text as the truth. Add a contract test.

<a id="work-3"></a>

#### WORK-3, UX-2, VIS-1: deleting a gallery image is one hover click, permanent, with no undo · ✔ verified

- **Where:** [frontend/components/workspace/gallery-panel.tsx:157](../../frontend/components/workspace/gallery-panel.tsx#L157), [frontend/components/studio/slices/gallery.ts:100](../../frontend/components/studio/slices/gallery.ts#L100), [backend/src/commands/gallery.rs:135](../../backend/src/commands/gallery.rs#L135), [gallery.rs:161](../../backend/src/commands/gallery.rs#L161)
- **What happens:** The red trash button in the tile corner deletes the database row and the history job, then `fs::remove_file`s the image. Nothing goes to the Recycle Bin, and there is no confirm or undo. Job History asks for confirmation (with Shift to skip), so the two paths don't match. The selection goes to empty rather than the next image. A failure is re-thrown into a `void` call, so it becomes an unhandled rejection.
- **Why it matters:** One stray click while moving across the grid permanently destroys work.
- **Fix:** Send files to the Recycle Bin (`trash` crate) and/or show an "Image deleted · Undo" toast with a delayed commit. Use the same confirm pattern as History.

### 4.3 Medium

<a id="comfy-12"></a>

#### COMFY-12, E2E-21: "installing" is never written, so jobs start against a runtime being wiped · ✔ verified

- **Where:** [backend/src/commands/runtime.rs:53](../../backend/src/commands/runtime.rs#L53), [runtime.rs:171](../../backend/src/commands/runtime.rs#L171), [backend/src/download_manager/steps.rs:259](../../backend/src/download_manager/steps.rs#L259), [backend/src/generate/run.rs:153](../../backend/src/generate/run.rs#L153), [frontend/components/settings/settings-comfy-card.tsx:62](../../frontend/components/settings/settings-comfy-card.tsx#L62)
- **What happens:** During Reinstall, the DB row stays "ready" while ComfyUI is stopped and its folder deleted, so all six "is it installing?" checks never fire. Queued jobs restart ComfyUI against a half-extracted tree. Stop doesn't stick either while jobs are queued, because the next job starts ComfyUI again.
- **Why it matters:** Failures like "a file is still in use" and "portable install is incomplete" mid-reinstall.
- **Fix:** Write `installing` for the length of the runtime job and hold the GPU lane. Make Stop pause the queue (or confirm first). Warn in Settings when jobs are active.

<a id="comfy-8"></a>

#### COMFY-8: a crashed app leaves ComfyUI running, and the cleanup never matches its path · ~ likely

- **Where:** [backend/src/lib.rs:188](../../backend/src/lib.rs#L188), [backend/src/comfy/process.rs:173](../../backend/src/comfy/process.rs#L173), [process.rs:200](../../backend/src/comfy/process.rs#L200), [backend/src/download_manager/steps.rs:281](../../backend/src/download_manager/steps.rs#L281)
- **What happens:** No Windows Job Object is used, so if the host crashes or is killed, `python.exe` keeps running and holding VRAM. Stop only knows the in-memory child process. The orphan-killer compares against the stored `\\?\C:\…` path, which never matches what Windows reports (`C:\…`).
- **Why it matters:** Out-of-memory errors next session, a Stop that does nothing, and moves or reinstalls failing with "file in use".
- **Fix:** Spawn ComfyUI inside a Job Object with kill-on-close. Store the PID. Normalise paths before comparing.

<a id="comfy-16"></a>

#### COMFY-16, IPC-16: nobody watches ComfyUI; crashes go unnoticed and the crash log is wiped · ✔ verified

- **Where:** [backend/src/comfy/process.rs:53](../../backend/src/comfy/process.rs#L53), [backend/src/commands/runtime.rs:123](../../backend/src/commands/runtime.rs#L123), [backend/src/generate/wait.rs:411](../../backend/src/generate/wait.rs#L411), [backend/src/lib.rs:38](../../backend/src/lib.rs#L38), [frontend/components/studio/slices/runtime.ts:46](../../frontend/components/studio/slices/runtime.ts#L46)
- **What happens:** If ComfyUI dies mid-job (out of memory, for example), the job fails with a raw websocket error, the status stays "running", and the next job restarts it. The log file is opened with `truncate`, which wipes the crash output. After an app crash the DB still says "running", so auto-start never fires.
- **Fix:** Add a small watcher thread that updates status and sends the log tail when the process exits. Keep the previous log file. Reset stale running/starting rows at boot.

<a id="gen-5"></a>

#### GEN-5, E2E-3, IPC-9: after a data-folder move only one paused job comes back; the rest vanish · ✔ verified

- **Where:** [backend/src/commands/data_dir.rs:64](../../backend/src/commands/data_dir.rs#L64), [backend/src/job_spawn.rs:434](../../backend/src/job_spawn.rs#L434), [backend/src/comfy_queue.rs:377](../../backend/src/comfy_queue.rs#L377)
- **What happens:** The move marks _every_ queued job "paused". After relaunch, each one is written into the queue's single "paused holder" slot, overwriting the one before. Only the last one shows; the others are stuck in the DB with no button to resume them.
- **Fix:** During a move, pause only the running job and leave the rest queued. Or restore extra paused jobs as waiting jobs.

<a id="gapfile-2"></a>

#### GAPFILE-2: Reinstall can permanently delete the user's own ComfyUI custom nodes · ✔ verified

- **Where:** [backend/src/comfy/install.rs:213](../../backend/src/comfy/install.rs#L213), [install.rs:283](../../backend/src/comfy/install.rs#L283), [backend/src/comfy/install_fs.rs:11](../../backend/src/comfy/install_fs.rs#L11), [install_fs.rs:28](../../backend/src/comfy/install_fs.rs#L28), [install_fs.rs:89](../../backend/src/comfy/install_fs.rs#L89)
- **What happens:** The extract step backs up `custom_nodes` to a fixed folder, and a later step restores it. There are two ways to lose the backup:
  - **Retry after a failed configure step:** extract deletes the existing backup (the _only_ copy of the user's nodes) and backs up the stock nodes in its place.
  - **Restore fails halfway:** the error handler deletes the backup.
    The copy also follows junctions, so a junctioned dev node becomes a plain copy, and a junction loop recurses forever.
- **Fix:** Never delete an existing backup at the start. Keep timestamped backups, and never delete one when restore fails; tell the user where it is. Move with rename. Don't follow reparse points.

<a id="gapclass-3"></a>

#### GAPCLASS-3: an app update silently replaces ComfyUI at launch and deletes the working copy first · ✔ verified

- **Where:** [backend/src/lib.rs:155](../../backend/src/lib.rs#L155), [backend/src/commands/runtime.rs:42](../../backend/src/commands/runtime.rs#L42), [backend/src/comfy/install.rs:186](../../backend/src/comfy/install.rs#L186), [backend/src/comfy/install_archive.rs:105](../../backend/src/comfy/install_archive.rs#L105)
- **What happens:** A version-pin change starts a 2 GB download and reinstall at launch with no prompt. The extract step deletes the old runtime _before_ unpacking and checking the new one. The archive check is just "bigger than 1.5 GB", so a failed unpack (disk full, antivirus, truncated archive) leaves no runtime at all.
- **Fix:** Unpack to `portable.new`, check it, then swap folders. Ask before a big upgrade download, or wait until the queue is idle. Check free space first.

<a id="install-2"></a>

#### INSTALL-2: uninstalling the last Official Blueprint brings the setup wizard back, and can leave it stuck · ✔ verified

- **Where:** [frontend/components/libraries/blueprint-picker-dialog.tsx:181](../../frontend/components/libraries/blueprint-picker-dialog.tsx#L181), [frontend/lib/first-run/helpers.ts:118](../../frontend/lib/first-run/helpers.ts#L118), [frontend/components/shell/onboarding-overlay.tsx:488](../../frontend/components/shell/onboarding-overlay.tsx#L488), [frontend/lib/first-run/plan-install.ts:31](../../frontend/lib/first-run/plan-install.ts#L31)
- **What happens:** The gate needs at least one Official Blueprint installed, and the uninstall dialog doesn't warn about that. In the same session, the overlay's step and "already started" flag are never reset, so it sits on "Starting blueprint install…" forever with no buttons. Next session, under-spec users see the hardware warning again.
- **Fix:** Save `first_run_complete` and gate only on that. Reset the overlay state when it closes. Warn in the confirm dialog.

<a id="install-3"></a>

#### INSTALL-3: first-run Blueprint install errors are swallowed and hidden, so the wizard hangs · ✔ verified

- **Where:** [frontend/components/studio/slices/settings.ts:252](../../frontend/components/studio/slices/settings.ts#L252), [frontend/components/shell/onboarding-overlay.tsx:557](../../frontend/components/shell/onboarding-overlay.tsx#L557), [onboarding-overlay.tsx:809](../../frontend/components/shell/onboarding-overlay.tsx#L809), [frontend/components/ui/toast.tsx:76](../../frontend/components/ui/toast.tsx#L76)
- **What happens:** `requestBlueprintInstall` catches errors and only shows a toast, and that toast sits _under_ the overlay. So the overlay's own error handling is dead code: it waits forever with no Retry. The test mocks a rejection the real code can never produce.
- **Fix:** Rethrow (or return a result). Add a watchdog ("no job appeared within N seconds"). Fix the test.

<a id="install-6"></a>

#### INSTALL-6: going back to the Storage step picks "Default" and moves a custom library back · ✔ verified

- **Where:** [frontend/components/shell/onboarding-overlay.tsx:126](../../frontend/components/shell/onboarding-overlay.tsx#L126), [onboarding-overlay.tsx:382](../../frontend/components/shell/onboarding-overlay.tsx#L382), [backend/src/commands/data_dir.rs:177](../../backend/src/commands/data_dir.rs#L177)
- **What happens:** The Storage step always starts on "Default". Press Back then Continue, and it moves the library back to the default folder (often a small C: drive) and restarts the app, with no move progress screen.
- **Fix:** Start the step from `storageInfo`. Skip `setDataDir` when nothing changed.

<a id="install-15"></a>

#### INSTALL-15: if the catalog fails to load, first-run shows an empty grid with no way forward · ✔ verified

- **Where:** [frontend/components/studio/bootstrap/startup-hydrate.ts:330](../../frontend/components/studio/bootstrap/startup-hydrate.ts#L330), [frontend/components/shell/onboarding-overlay.tsx:765](../../frontend/components/shell/onboarding-overlay.tsx#L765)
- **What happens:** "Pick your first Blueprint" shows an empty grid with Continue disabled, and no message or Retry. Existing users get covered by this screen too.
- **Fix:** Show an error state with the message and a Retry button.

<a id="dl-4"></a>

#### DL-4: pausing one download hides the next running one and any other paused ones · ✔ verified

- **Where:** [backend/src/download_manager/api.rs:73](../../backend/src/download_manager/api.rs#L73), [backend/src/db/downloads.rs:77](../../backend/src/db/downloads.rs#L77), [frontend/components/libraries/downloads-panel.tsx:38](../../frontend/components/libraries/downloads-panel.tsx#L38)
- **What happens:** The snapshot shows only the first running-or-paused job. Pause A, B starts, and the panel still shows A, while B's controls are invisible. A second paused job disappears from the panel entirely.
- **Fix:** Return the running job, plus a separate list of paused jobs. Make Install on a paused item resume it.

<a id="dl-6"></a>

#### DL-6, E2E-13: resuming a download can glue two different files together · ✔ verified

- **Where:** [backend/src/download/transfer.rs:53](../../backend/src/download/transfer.rs#L53), [transfer.rs:98](../../backend/src/download/transfer.rs#L98), [backend/src/download/local.rs:108](../../backend/src/download/local.rs#L108), [backend/src/blueprints/install.rs:105](../../backend/src/blueprints/install.rs#L105)
- **What happens:** Resume sends a Range request with no ETag/If-Range check, and doesn't check where the server's reply starts. If the upstream file changed and grew (a Hugging Face `resolve/main` re-upload, a new CivitAI version, a same-named file from a different source), the new file's tail is appended to the old file's head. The size check and the header check both pass.
- **Why it matters:** A "complete" model that produces garbage, with no error.
- **Fix:** Resume only from a `.part` file whose recorded URL and ETag match. Send If-Range. Verify the hash when one is known.

<a id="dl-8"></a>

#### DL-8, E2E-28, DL-25, GAPARCH-5: Pause and Cancel do nothing during unpack, pip and git steps, and "paused" is a plain text error · ✔ verified

- **Where:** [backend/src/download_manager/api.rs:207](../../backend/src/download_manager/api.rs#L207), [backend/src/download_manager/worker.rs:201](../../backend/src/download_manager/worker.rs#L201), [backend/src/download/controls.rs:7](../../backend/src/download/controls.rs#L7), [backend/src/prompt_tools/ensure.rs:319](../../backend/src/prompt_tools/ensure.rs#L319), [backend/src/loras/install.rs:59](../../backend/src/loras/install.rs#L59), [backend/src/upscale/nodes.rs:281](../../backend/src/upscale/nodes.rs#L281), [backend/src/archive_zip.rs:105](../../backend/src/archive_zip.rs#L105)
- **What happens:**
  - Pause and cancel are two global flags, and only the HTTP read loop checks them. Extract, configure, pip and git steps ignore them, and the flags are wiped when the job ends.
  - Some installers call `clear_cancel()`, which also clears a pending _pause_.
  - Resuming job B clears a pause meant for job A.
  - During a custom-node zip download, the "paused" error is treated as "zip failed". The code falls back to `git clone`, which ignores pause. So the step either finishes anyway (pause lost) or fails with "zip: paused | git: …".
- **Fix:** Use a per-job cancel token (Run/Pause/Cancel). Use a typed error such as `StepError::{Paused, Cancelled, Failed}`. Check the token between steps and inside long ones, and kill child processes when cancelled.

<a id="dl-18"></a>

#### DL-18, SEC-14: CivitAI page links resolve to "newest version, any base model", and errors are hidden · ✔ verified

- **Where:** [backend/src/providers/civitai.rs:174](../../backend/src/providers/civitai.rs#L174), [civitai.rs:292](../../backend/src/providers/civitai.rs#L292), [backend/src/blueprints/crud.rs:179](../../backend/src/blueprints/crud.rs#L179), [frontend/components/creator/use-recipe-blueprint-form.ts:200](../../frontend/components/creator/use-recipe-blueprint-form.ts#L200)
- **What happens:** User Blueprints save the CivitAI _page_ URL, so every install re-resolves it to whatever version is newest. That might be a different base model, saved under the old filename. API errors (rate limits, needing a key) are swapped for "open a page with ?modelVersionId=…". The LoRA form saves the pinned URL, so the two flows behave differently.
- **Fix:** Save the version-pinned download URL. Pass API errors through. Filter versions by architecture.

<a id="dl-20"></a>

#### DL-20: "Flux.1 Krea" LoRAs are filed under the separate Krea 2 architecture · ✔ verified

- **Where:** [backend/src/providers/civitai.rs:341](../../backend/src/providers/civitai.rs#L341), [civitai.rs:384](../../backend/src/providers/civitai.rs#L384)
- **What happens:** The `krea` check runs before the `flux` check, so a FLUX.1 Krea finetune's LoRAs get the Krea 2 architecture. They are useless there and missing from Flux. NoobAI LoRAs are skipped entirely.
- **Fix:** Check `flux` first. Map `noobai` to Illustrious. Add a table test of real CivitAI `baseModel` strings.

<a id="gen-1"></a>

#### GEN-1: pausing near the end of a job parks a finished job and blocks the whole queue · ✔ verified

- **Where:** [backend/src/comfy_queue.rs:285](../../backend/src/comfy_queue.rs#L285), [comfy_queue.rs:465](../../backend/src/comfy_queue.rs#L465), [backend/src/commands/jobs.rs:113](../../backend/src/commands/jobs.rs#L113), [backend/src/job_spawn.rs:340](../../backend/src/job_spawn.rs#L340)
- **What happens:** If Pause lands while images are being saved, the job still finishes OK. But the lane guard sees "paused" and parks it, so everything waits. Resume fails ("not paused", because the DB says completed). Cancel then wrongly marks the finished job "cancelled".
- **Fix:** Park only when the work actually returned "paused". Treat a late pause as a no-op.

<a id="gen-2"></a>

#### GEN-2, RECIPE-14: SUPIR and Ultimate SD Upscale nodes are installed but the running ComfyUI is never restarted · ✔ verified

- **Where:** [backend/src/generate/run.rs:115](../../backend/src/generate/run.rs#L115), [run.rs:48](../../backend/src/generate/run.rs#L48), [run.rs:180](../../backend/src/generate/run.rs#L180), [backend/src/download_manager/steps.rs:170](../../backend/src/download_manager/steps.rs#L170), [backend/src/upscale/nodes.rs:137](../../backend/src/upscale/nodes.rs#L137), [backend/src/upscale/catalog.rs:141](../../backend/src/upscale/catalog.rs#L141)
- **What happens:** Generate installs SUPIR or USDU _before_ the "did the extensions change?" check, so the check always says no, and the reload is skipped. ComfyUI loads nodes only at start, so it rejects `SUPIR_Upscale` / `UltimateSDUpscale`. The Download Manager's SUPIR step also skips the import patch and pip packages. This only bites when a pack is missing or off-pin while ComfyUI is running (for example after a pin bump or a failed install).
- **Fix:** Let `ensure_workflow_extensions` do every install and report "changed". Or check `/object_info` for the needed classes and restart when one is missing.

<a id="gen-3"></a>

#### GEN-3, GEN-17: Cancel frees the GPU slot before the old job has stopped, so two jobs overlap · ✔ verified

- **Where:** [backend/src/commands/generate.rs:108](../../backend/src/commands/generate.rs#L108), [backend/src/commands/jobs.rs:226](../../backend/src/commands/jobs.rs#L226), [backend/src/generate/run.rs:150](../../backend/src/generate/run.rs#L150), [run.rs:48](../../backend/src/generate/run.rs#L48)
- **What happens:** Cancel releases the lane at once. The cancelled worker only notices at its next poll, and there are no polls during node installs, ComfyUI start, the up-to-7-minute health wait, or the extension-reload stop/start. The next job starts meanwhile, and can have ComfyUI killed under it by the old worker's reload. Pause and Cancel on "Starting runtime…" do nothing for minutes.
- **Fix:** Only the worker's exit should free the lane. Cancel sets the flag, sends the interrupt, and marks the item "cancelling". Add cancel checks inside the start, health and install loops.

<a id="gen-4"></a>

#### GEN-4, E2E-26: job status changes are never checked, so finished jobs get overwritten · ✔ verified

- **Where:** [backend/src/db/jobs.rs:138](../../backend/src/db/jobs.rs#L138), [backend/src/commands/generate.rs:138](../../backend/src/commands/generate.rs#L138), [backend/src/job_spawn.rs:341](../../backend/src/job_spawn.rs#L341), [backend/src/generate/run.rs:216](../../backend/src/generate/run.rs#L216), [backend/src/commands/jobs.rs:35](../../backend/src/commands/jobs.rs#L35)
- **What happens:** `UPDATE jobs SET status = ?` accepts anything. Cancel on a just-completed job marks it "cancelled". A worker that finishes after Cancel writes "completed" and saves images to the gallery after the user saw "Cancelled", because the save loop never re-checks. There is also an unused IPC command that lets the frontend write any status.
- **Fix:** Add `transition(id, from, to)` using `WHERE status IN (…)`. Check for cancel before saving outputs. Remove `update_job_status`.

<a id="gen-6"></a>

#### GEN-6, E2E-9: queue order isn't kept across a restart · ✔ verified

- **Where:** [backend/src/job_spawn.rs:422](../../backend/src/job_spawn.rs#L422), [backend/src/comfy_queue.rs:219](../../backend/src/comfy_queue.rs#L219), [backend/src/db/jobs.rs:167](../../backend/src/db/jobs.rs#L167), [jobs.rs:109](../../backend/src/db/jobs.rs#L109)
- **What happens:** Reordering renumbers only waiting jobs. The running job keeps an old, larger number, so after a restart it sorts last. Rebuild also starts one thread per job, and each pushes itself onto the queue, so order depends on thread scheduling. A resume-to-front is never saved.
- **Fix:** Store one order for the whole queue. Rebuild the in-memory queue synchronously, under the lock, before starting workers.

<a id="e2e-8"></a>

#### E2E-8: Resume doesn't put the paused job first · ✔ verified

- **Where:** [backend/src/commands/jobs.rs:158](../../backend/src/commands/jobs.rs#L158), [backend/src/comfy_queue.rs:386](../../backend/src/comfy_queue.rs#L386), [backend/src/job_spawn.rs:71](../../backend/src/job_spawn.rs#L71)
- **What happens:** Resume clears the paused slot and wakes the waiting jobs _before_ the resumed job is re-queued at the front. The waiting job at the head grabs the lane first.
- **Fix:** Turn the held job back into a front-of-queue entry under the same lock, before waking anyone.

<a id="gen-8"></a>

#### GEN-8: a fixed 15-minute limit, and failures after submit never stop ComfyUI · ✔ verified

- **Where:** [backend/src/generate/run.rs:208](../../backend/src/generate/run.rs#L208), [backend/src/generate/wait.rs:327](../../backend/src/generate/wait.rs#L327), [wait.rs:411](../../backend/src/generate/wait.rs#L411)
- **What happens:** Slow but healthy jobs fail at 15 minutes (model load counts toward that). On timeout or error, nothing interrupts the prompt or removes it from ComfyUI's queue. The "failed" job keeps the GPU, the next job looks stuck at 0%, and its outputs pile up in `ComfyUI/output`.
- **Fix:** Use an inactivity timeout instead. On any error after submit, call `/interrupt` and remove the prompt from ComfyUI's queue.

<a id="gen-9"></a>

#### GEN-9: running the exact same prompt twice fails (ComfyUI cache points at a file we deleted) · ~ likely

- **Where:** [backend/src/generate/run.rs:225](../../backend/src/generate/run.rs#L225), [backend/src/generate/gallery.rs:218](../../backend/src/generate/gallery.rs#L218), [backend/src/recipe/arch/krea2.rs:103](../../backend/src/recipe/arch/krea2.rs#L103)
- **What happens:** With a fixed seed and unchanged settings, ComfyUI returns its cached result, which names an output file the app already deleted. `/view` returns 404 and the job fails.
- **Fix:** Put the job id in `filename_prefix`, so every graph is unique and outputs are easy to trace.

<a id="gen-11"></a>

#### GEN-11, IPC-14, E2E-27: generate workers have no crash guard · ✔ verified

- **Where:** [backend/src/commands/generate.rs:75](../../backend/src/commands/generate.rs#L75), [backend/src/job_spawn.rs:129](../../backend/src/job_spawn.rs#L129), [job_spawn.rs:422](../../backend/src/job_spawn.rs#L422)
- **What happens:** Prompt Tools workers wrap their work in `catch_unwind`; generate workers don't. A panic leaves the job "running" with no final event, and every launch re-runs it, so a deterministic panic repeats forever.
- **Fix:** Use one shared spawn helper with `catch_unwind` that always finishes the job.

<a id="recipe-2"></a>

#### RECIPE-2: the "Illustrious" architecture always forces v-prediction, but most Illustrious models aren't v-pred · ~ likely

- **Where:** [backend/src/recipe/arch/checkpoint.rs:36](../../backend/src/recipe/arch/checkpoint.rs#L36), [checkpoint.rs:123](../../backend/src/recipe/arch/checkpoint.rs#L123), [frontend/lib/creator-arches.ts:445](../../frontend/lib/creator-arches.ts#L445), [docs/contributing/architecture-catalog.md:51](../../docs/contributing/architecture-catalog.md#L51)
- **What happens:** In Creator, the option is just labelled "Illustrious". Picking it for a normal (eps) Illustrious checkpoint gives washed-out or blown-out images. The docs say to use SDXL instead, but the UI doesn't. The shipped NoobAI pack is correct. (The verifier noted that the CivitAI importer only tags LoRAs, so it isn't affected.)
- **Fix:** Rename the option "Illustrious / NoobAI v-pred", or split it into `illustrious` (eps) and `noobai-vpred`.

<a id="recipe-3"></a>

#### RECIPE-3: Z-Image Base runs CFG 4 against an empty negative and can't take a negative prompt · ✔ verified

- **Where:** [backend/src/recipe/arch/z_image.rs:67](../../backend/src/recipe/arch/z_image.rs#L67), [content/blueprints/z-image-base/manifest.json](../../content/blueprints/z-image-base/manifest.json)
- **What happens:** The negative is always zeroed out. The official template encodes an empty prompt and uses 25 steps. The manifest also hides the negative box.
- **Fix:** Use the Qwen-Image approach (encode the negative when CFG > 1). Turn `negative` on for Base, and use about 25–30 steps.

<a id="recipe-12"></a>

#### RECIPE-12, BP-3, E2E-17: uninstall protection is too narrow and deletes shared files that are still needed · ✔ verified

- **Where:** [backend/src/blueprints/uninstall.rs:17](../../backend/src/blueprints/uninstall.rs#L17), [uninstall.rs:58](../../backend/src/blueprints/uninstall.rs#L58), [backend/src/upscale/types.rs:9](../../backend/src/upscale/types.rs#L9), [backend/src/loras/uninstall.rs:23](../../backend/src/loras/uninstall.rs#L23)
- **What happens:** Only _fully installed_ Blueprints protect their files, and only within their own kind. Uninstalling SDXL Base deletes the checkpoint SUPIR needs (a 6.9 GB re-download). Uninstalling Flux Dev while Flux Schnell is mid-install deletes the shared encoders. Keys are case-sensitive strings, so `VAE/…` and `vae/…` don't match.
- **Fix:** Build one protect set across all kinds, covering any pack with a ready file or an active download. Normalise keys.

<a id="bp-11"></a>

#### BP-11, E2E-16: uninstall and delete ignore running work and stop halfway · ✔ verified

- **Where:** [backend/src/blueprints/uninstall.rs:44](../../backend/src/blueprints/uninstall.rs#L44), [uninstall.rs:85](../../backend/src/blueprints/uninstall.rs#L85), [backend/src/blueprints/crud.rs:233](../../backend/src/blueprints/crud.rs#L233), [frontend/components/creator/creator-panel.tsx:189](../../frontend/components/creator/creator-panel.tsx#L189)
- **What happens:** Deleting a Blueprint while it installs leaves the download running with nowhere to go, and leaves queued jobs to fail later. Uninstall stops at the first file it can't delete (ComfyUI holds loaded models open on Windows). The pack is left half-removed, and the user isn't told what was deleted.
- **Fix:** Cancel matching downloads and handle queued jobs first. Free VRAM. Keep going past failures and report removed / kept / failed.

<a id="bp-2"></a>

#### BP-2: the saved remote-size cache never expires, so a model updated upstream looks "Not installed" forever · ✔ verified

- **Where:** [backend/src/blueprints/cache.rs:22](../../backend/src/blueprints/cache.rs#L22), [cache.rs:69](../../backend/src/blueprints/cache.rs#L69), [backend/src/blueprints/install.rs:249](../../backend/src/blueprints/install.rs#L249), [backend/src/blueprints/list.rs:213](../../backend/src/blueprints/list.rs#L213), [backend/src/download_manager/steps.rs:85](../../backend/src/download_manager/steps.rs#L85)
- **What happens:** After an upstream re-upload, the new file downloads fine, but readiness compares it to the old cached size. Every Install then "finishes" instantly while the pack stays Not installed.
- **Fix:** Refresh the cache from the download step's fresh probe and add a TTL. Better still, use the install ledger ([GAPARCH-3](#gaparch-3)).

<a id="bp-4"></a>

#### BP-4, SHELL-1, E2E-14: saving a new Blueprint or LoRA silently overwrites an existing one with the same id · ✔ verified

- **Where:** [backend/src/blueprints/crud.rs:152](../../backend/src/blueprints/crud.rs#L152), [crud.rs:199](../../backend/src/blueprints/crud.rs#L199), [backend/src/blueprints/paths.rs:52](../../backend/src/blueprints/paths.rs#L52), [backend/src/loras/user.rs:37](../../backend/src/loras/user.rs#L37), [frontend/components/creator/use-recipe-blueprint-form.ts:62](../../frontend/components/creator/use-recipe-blueprint-form.ts#L62), [frontend/components/creator/use-creator-lora-form.ts:47](../../frontend/components/creator/use-creator-lora-form.ts#L47)
- **What happens:** The id is made from the name ("My Flux" and "My Flux!" both become `my-flux`). Save never checks whether that id is already used, so the old manifest is replaced and its thumbnail kept. The id check also allows capital letters, which clash on Windows.
- **Fix:** Add a "create only" mode that refuses an existing id (case-insensitive), suggest `my-flux-2`, and lowercase ids.

<a id="bp-13"></a>

#### BP-13: every Prompt Tools run repeats the install routine, and can pip-install into the live ComfyUI · ✔ verified

- **Where:** [backend/src/prompt_tools/run.rs:107](../../backend/src/prompt_tools/run.rs#L107), [run.rs:180](../../backend/src/prompt_tools/run.rs#L180), [backend/src/prompt_tools/ensure.rs:128](../../backend/src/prompt_tools/ensure.rs#L128), [ensure.rs:263](../../backend/src/prompt_tools/ensure.rs#L263), [ensure.rs:364](../../backend/src/prompt_tools/ensure.rs#L364)
- **What happens:** "Installing Prompt Tools…" flashes on every run. After a node-load failure the deps marker is cleared, so the next run pip-installs while ComfyUI is running (in-use `.pyd` files fail). pip's output is thrown away, so the run retries and fails the same way every time.
- **Fix:** The run path should only check readiness, never install. Stop ComfyUI before pip. Capture pip's output into the error or a log.

<a id="store-3"></a>

#### STORE-3, TOOLS-3, IPC-7, E2E-12, E2E-11: Prompt Tools events go to the image-generation handler · ✔ verified

- **Where:** [frontend/components/studio/slices/tools.ts:202](../../frontend/components/studio/slices/tools.ts#L202), [tools.ts:175](../../frontend/components/studio/slices/tools.ts#L175), [tools.ts:353](../../frontend/components/studio/slices/tools.ts#L353), [frontend/components/studio/bootstrap/host-listeners-jobs.ts:48](../../frontend/components/studio/bootstrap/host-listeners-jobs.ts#L48), [frontend/components/studio/bootstrap/startup-hydrate.ts:135](../../frontend/components/studio/bootstrap/startup-hydrate.ts#L135), [backend/src/prompt_tools/run.rs:139](../../backend/src/prompt_tools/run.rs#L139), [backend/src/job_spawn.rs:244](../../backend/src/job_spawn.rs#L244), [backend/src/ipc.rs:13](../../backend/src/ipc.rs#L13)
- **What happens:** Tool events are matched only by the job id the panel holds, and progress events carry no job kind. Anything that doesn't match falls through to image generation. That includes:
  - an early error before the id arrives
  - a job rebuilt after a restart (hydrate sets the id to null)
  - the cancel sent when the Enhance button re-seeds
  - the **second "done" event**: every run sends "done" twice, first with only text, then with the full result. The first one clears the job id and sets `negative` to null.
    Results: "Generation failed" or "Cancelled" toasts for tool jobs, the panel stuck on "Waiting in queue…", results lost after a restart, and the suggested negative prompt **never** reaching the UI.
- **Fix:** Send one final event using the typed struct. Add `kind` to `JobProgress` and route on it. Rebuild tool state from queued prompt-tool jobs at startup.

<a id="store-6"></a>

#### STORE-6: startup ordering race can keep the splash up for 20 s and stop session saving · ~ likely

- **Where:** [frontend/components/studio/bootstrap/startup-hydrate.ts:104](../../frontend/components/studio/bootstrap/startup-hydrate.ts#L104), [startup-hydrate.ts:153](../../frontend/components/studio/bootstrap/startup-hydrate.ts#L153), [startup-hydrate.ts:38](../../frontend/components/studio/bootstrap/startup-hydrate.ts#L38), [frontend/lib/blueprint-session/apply-detail.ts:103](../../frontend/lib/blueprint-session/apply-detail.ts#L103)
- **What happens:** `settingsReady` is set _before_ an await, while the session flags are set after it, and the code reads a stale store snapshot. Restoring onto a `/tools` route also never clears the "don't save" gate. The splash then waits for the 20 s safety timer, onboarding may not appear, and image-session saving stays off.
- **Fix:** Set all the flags together, before any await, and re-read the store after each await. Better: one explicit startup state machine.

<a id="store-11"></a>

#### STORE-11: a stale pending LoRA install hijacks a later token-dialog confirm · ✔ verified

- **Where:** [frontend/components/studio/slices/settings.ts:293](../../frontend/components/studio/slices/settings.ts#L293), [frontend/components/studio/studio-dialogs.tsx:186](../../frontend/components/studio/studio-dialogs.tsx#L186), [frontend/lib/catalog-install/apply-gate.ts:8](../../frontend/lib/catalog-install/apply-gate.ts#L8)
- **What happens:** Cancel a CivitAI key prompt for a LoRA, then later confirm the Hugging Face token for a Blueprint. The old LoRA installs and the Blueprint doesn't.
- **Fix:** Use one `pendingInstall` value that every gate replaces and every cancel clears.

<a id="work-1"></a>

#### WORK-1: Blueprint size defaults are ignored, so SD 1.5 renders at 1024 · ✔ verified

- **Where:** [frontend/lib/blueprint-session/apply-detail.ts:79](../../frontend/lib/blueprint-session/apply-detail.ts#L79), [frontend/components/studio/slices/generation.ts:63](../../frontend/components/studio/slices/generation.ts#L63), [content/blueprints/sd15/manifest.json](../../content/blueprints/sd15/manifest.json)
- **What happens:** On every pick, the pack's width and height are replaced by the global aspect and side length (1:1 / 1024 to start). SD 1.5, which says "Default size is 512x512", generates at 1024×1024: duplicated subjects and four times the compute. The test fixtures all default to 1024, which hides this.
- **Fix:** On a fresh pick, take size from the pack defaults. Add a 512-default test fixture.

<a id="work-4"></a>

#### WORK-4: a paused job locks the LoRA and Refine panels and freezes the progress bar · ✔ verified

- **Where:** [frontend/lib/generate-lane/apply-queue.ts:4](../../frontend/lib/generate-lane/apply-queue.ts#L4), [frontend/components/workspace/advanced-controls.tsx:343](../../frontend/components/workspace/advanced-controls.tsx#L343), [frontend/lib/generate-lane/apply-progress.ts:43](../../frontend/lib/generate-lane/apply-progress.ts#L43), [backend/src/comfy_queue.rs:36](../../backend/src/comfy_queue.rs#L36)
- **What happens:** A paused job counts as "generating", so LoRA and Refine stay greyed out with no explanation, and the progress line is stuck at its last step.
- **Fix:** Add a separate "paused" lane state, and clear the step counter on pause. See also [WORK-13](#work-13).

<a id="work-5"></a>

#### WORK-5: pressing Generate while a Blueprint is loading (or after the load fails) sends the old settings without LoRAs · ✔ verified

- **Where:** [frontend/components/studio/slices/generation.ts:137](../../frontend/components/studio/slices/generation.ts#L137), [frontend/lib/generate-lane/payload.ts:8](../../frontend/lib/generate-lane/payload.ts#L8), [frontend/components/studio/slices/tab-compute.ts:154](../../frontend/components/studio/slices/tab-compute.ts#L154), [frontend/components/studio/bootstrap/studio-bootstrap.tsx:99](../../frontend/components/studio/bootstrap/studio-bootstrap.tsx#L99)
- **What happens:** For example, a turbo model runs with SDXL's 28 steps and CFG 7, and the negative prompt and LoRAs are silently dropped. If the load fails, this mixed state stays for good.
- **Fix:** Block Generate until the loaded detail matches the selected Blueprint. On load failure, keep the previous selection.

<a id="work-6"></a>

#### WORK-6, UX-7, E2E-18: "Reuse all settings" from an image whose Blueprint was deleted applies them to a different one · ✔ verified

- **Where:** [frontend/components/studio/slices/gallery.ts:199](../../frontend/components/studio/slices/gallery.ts#L199), [frontend/lib/blueprint-session/apply-detail.ts:103](../../frontend/lib/blueprint-session/apply-detail.ts#L103), [frontend/components/studio/slices/tab-compute.ts:20](../../frontend/components/studio/slices/tab-compute.ts#L20), [frontend/lib/blueprint-session/pick.ts:6](../../frontend/lib/blueprint-session/pick.ts#L6)
- **What happens:** The fallback Blueprint gets the old recipe's steps, CFG, LoRAs and size, while the toast says "Settings loaded · From <deleted>". The missing id is also saved as the preferred Blueprint. A leftover pending recipe can also leak into a later load.
- **Fix:** Check the Blueprint exists first; if not, offer "reuse prompt only". Apply a recipe only when the ids match. Clear it on pick and on error.

<a id="work-8"></a>

#### WORK-8, UX-10, RECIPE-4: number controls aren't validated, and slider ranges ignore the model · ✔ verified

- **Where:** [frontend/components/workspace/advanced-controls.tsx:111](../../frontend/components/workspace/advanced-controls.tsx#L111), [advanced-controls.tsx:128](../../frontend/components/workspace/advanced-controls.tsx#L128), [advanced-controls.tsx:208](../../frontend/components/workspace/advanced-controls.tsx#L208), [advanced-controls.tsx:264](../../frontend/components/workspace/advanced-controls.tsx#L264), [frontend/lib/generated/bindings.ts:241](../../frontend/lib/generated/bindings.ts#L241), [backend/src/recipe/values.rs:21](../../backend/src/recipe/values.rs#L21), [backend/src/recipe/controls.rs:36](../../backend/src/recipe/controls.rs#L36)
- **What happens:**
  - Controls have no min, max or step in their definition.
  - Seed accepts negative or fractional values, and clearing any field writes 0.
  - Steps (1–50) and CFG (1–20) ranges are fixed for every model; turbo models want 4–8 steps.
  - Sliders clamp only what they _show_, so a reused CFG 0.8 displays as 1.0 but sends 0.8.
  - Flux "Guidance" (default 3.5) ends up in a whole-number box.
  - The backend doesn't validate either: a u64 seed wraps negative.
    The frontend already rounds width and height. The rest fails late in ComfyUI or quietly gives bad output.
- **Fix:** Add min/max/step/integer per architecture, use them in the UI, clamp what is stored, and validate once in `recipe::compile`.

<a id="store-24"></a>

#### STORE-24, WORK-10, VIS-7, UX-13: the lightbox restarts on every live-preview frame · ✔ verified

- **Where:** [frontend/components/studio/media-workspace.tsx:208](../../frontend/components/studio/media-workspace.tsx#L208), [frontend/components/studio/slices/generation.ts:99](../../frontend/components/studio/slices/generation.ts#L99), [frontend/components/studio/use-media-stage-props.ts:138](../../frontend/components/studio/use-media-stage-props.ts#L138), [frontend/components/workspace/image-lightbox.tsx:338](../../frontend/components/workspace/image-lightbox.tsx#L338)
- **What happens:** The lightbox is keyed on the image URL, and each preview frame gets a new `?t=` URL. During a generation it flickers, replays its animation and resets zoom. If a job fails while it is open, it pops open by itself on the next run. (UX-13's request for an info panel and prev/next is under [missing features](#missing).)
- **Fix:** Key it on the item id or "live". Derive `open` from `lightboxOpen && stageSrc`.

<a id="vis-2"></a>

#### VIS-2: clicking the "Seed" label resets the seed to random · ✔ verified

- **Where:** [frontend/components/workspace/advanced-controls.tsx:131](../../frontend/components/workspace/advanced-controls.tsx#L131)
- **What happens:** One `<label>` wraps the caption, the "Random seed" button and the input. Clicking the caption triggers the button, so a pinned seed is lost. The input also has no accessible name.
- **Fix:** Use a `<div>` and give the input an explicit label. Fix the same pattern in the Refine selects.

<a id="shell-4"></a>

#### SHELL-4: pasting a specific CivitAI version, or just tabbing past the field, replaces every LoRA variant with "latest" · ✔ verified

- **Where:** [frontend/components/creator/creator-lora-variants-section.tsx:80](../../frontend/components/creator/creator-lora-variants-section.tsx#L80), [frontend/components/creator/use-creator-lora-form.ts:86](../../frontend/components/creator/use-creator-lora-form.ts#L86), [backend/src/providers/civitai.rs:404](../../backend/src/providers/civitai.rs#L404)
- **What happens:** Row 0 auto-expands on every blur, even in edit mode. It replaces every row, pinned versions and hand-typed rows included.
- **Fix:** Only expand model-page URLs, only on an explicit action, and fill empty rows rather than replacing. Never auto-expand in edit mode.

<a id="tools-2"></a>

#### TOOLS-2, UX-4: Prompt Tools can't see the active Image Blueprint, so "Auto" is always Flux and the negative is dropped · ✔ verified

- **Where:** [frontend/components/studio/slices/tools.ts:138](../../frontend/components/studio/slices/tools.ts#L138), [frontend/components/studio/slices/tab-compute.ts:9](../../frontend/components/studio/slices/tab-compute.ts#L9), [frontend/components/tools/use-tool-studio-bridge.ts:13](../../frontend/components/tools/use-tool-studio-bridge.ts#L13), [backend/src/prompt_tools/types.rs:102](../../backend/src/prompt_tools/types.rs#L102)
- **What happens:** On `/tools`, the tab's Blueprint list is empty, so the architecture is unknown. "Auto" falls back to Flux prose (no SDXL tags), and "Use in Studio" drops the negative prompt.
- **Fix:** Work out the architecture from the Image tab's Blueprints (or remember the last media tab). Show "Auto · SDXL".

### 4.4 Low

Short form: what goes wrong, then where.

- <a id="comfy-10"></a>**COMFY-10** ~ likely. The GPU probe helper doesn't drain its output pipes while waiting, so a very chatty `nvidia-smi` could time out (12 s) and lose the driver CUDA version. [process_cmd.rs:48](../../backend/src/process_cmd.rs#L48), [gpu/detect.rs:221](../../backend/src/gpu/detect.rs#L221).
- <a id="comfy-23"></a>**COMFY-23** ~ likely. The ComfyUI log is written in the Windows code page and read as strict UTF-8, so the useful error tail is lost on non-English systems. Set `PYTHONUTF8=1` and read lossily. [comfy/process.rs:92](../../backend/src/comfy/process.rs#L92), [process.rs:256](../../backend/src/comfy/process.rs#L256).
- <a id="comfy-25"></a>**COMFY-25** ✔. The pointer file is written without temp-file-and-rename (a crash mid-write gives an "empty library" scare). After a move, if the relaunch fails, the window can never close. [app_paths.rs:176](../../backend/src/app_paths.rs#L176), [data_dir.rs:239](../../backend/src/commands/data_dir.rs#L239).
- <a id="comfy-26"></a>**COMFY-26** ✔. Two identical GPUs collapse into one entry, "RTX 4080" and "4080 SUPER" are merged, and the NVIDIA build is picked from the alphabetically first card. [gpu/detect.rs:41](../../backend/src/gpu/detect.rs#L41), [gpu/portable.rs:73](../../backend/src/gpu/portable.rs#L73).
- <a id="comfy-30"></a>**COMFY-30** ~ likely. The bundled VC++ DLLs are only written when missing, so Python's older `vcruntime140` can sit next to a newer bundled `msvcp140`. [comfy/vc_redist.rs:145](../../backend/src/comfy/vc_redist.rs#L145).
- <a id="dl-7"></a>**DL-7** ✔. Any error text containing "416" deletes the partial file and restarts from zero (URLs, byte counts and hashes often contain "416"). Use a typed error. [download/transfer.rs:31](../../backend/src/download/transfer.rs#L31).
- <a id="dl-9"></a>**DL-9** ✔. A cancel that lands right as the worker picks the job gets overwritten, and the job finishes "done" with nothing downloaded. Claim jobs with `UPDATE … WHERE status='queued'`. [download_manager/worker.rs:170](../../backend/src/download_manager/worker.rs#L170).
- <a id="dl-16"></a>**DL-16** ~ likely. When resolving a URL fails, the size probe uses the HTML page URL and caches the page's size. [download/http.rs:59](../../backend/src/download/http.rs#L59).
- <a id="dl-17"></a>**DL-17** ✔. A CivitAI direct link's `type` / `format` query is dropped, so the primary (maybe fp32) file downloads instead. [providers/civitai.rs:173](../../backend/src/providers/civitai.rs#L173).
- <a id="dl-22"></a>**DL-22** ✔. A job's total size is taken from a partial local file, so the percentage jumps to about 100% early. [download_manager/plan.rs:127](../../backend/src/download_manager/plan.rs#L127).
- <a id="dl-24"></a>**DL-24** ✔. The download worker thread has no panic guard; one panic stops all downloads until restart. [download_manager/worker.rs:133](../../backend/src/download_manager/worker.rs#L133).
- <a id="dl-28"></a>**DL-28, BP-24** ✔. A failed "is this repo gated?" check is cached as "not gated" for the whole session (starting offline hides the token dialog). [providers/huggingface.rs:52](../../backend/src/providers/huggingface.rs#L52), [blueprints/list.rs:189](../../backend/src/blueprints/list.rs#L189).
- <a id="dl-29"></a>**DL-29** ✔. The HTML sniff reads only 16 bytes, so BOM, XML or JSON error bodies pass. The URL decoder also turns `+` into a space in paths. [download/local.rs:16](../../backend/src/download/local.rs#L16), [providers/mod.rs:169](../../backend/src/providers/mod.rs#L169).
- <a id="gen-7"></a>**GEN-7** ✔. Interrupted jobs re-run automatically at every launch (a surprise GPU load, a possible crash loop, duplicate images). Restore them as "paused" instead. [job_spawn.rs:415](../../backend/src/job_spawn.rs#L415).
- <a id="gen-15"></a>**GEN-15** ~ likely. History delete removes gallery rows before checking that the job can be deleted, under two separate locks. [commands/jobs.rs:258](../../backend/src/commands/jobs.rs#L258).
- <a id="gen-16"></a>**GEN-16, TOOLS-7, IPC-18** ✔. Reorder needs an exact list of waiting jobs. A drag that races a promotion fails, and the optimistic UI order is never rolled back; the returned snapshot is ignored. [comfy_queue.rs:345](../../backend/src/comfy_queue.rs#L345), [use-job-queue-actions.ts:28](../../frontend/components/jobs/use-job-queue-actions.ts#L28).
- <a id="gen-23"></a>**GEN-23** ✔. If one image of a batch fails, the job is marked "failed" though some images were saved. `/view` writes straight to the final file, leaving truncated PNGs. [generate/run.rs:224](../../backend/src/generate/run.rs#L224), [generate/api.rs:73](../../backend/src/generate/api.rs#L73).
- <a id="gen-27"></a>**GEN-27** ✔. Replacing a pack thumbnail deletes the old one before the new one is safely written. [thumbnails.rs:37](../../backend/src/thumbnails.rs#L37).
- <a id="recipe-5"></a>**RECIPE-5** ✔. A missing model role quietly falls back to "first file in the folder", so the same text encoder can be wired into every slot. [recipe/values.rs:45](../../backend/src/recipe/values.rs#L45).
- <a id="recipe-15"></a>**RECIPE-15** ~ likely. Ideogram 4 LoRAs patch only the conditional model, so their effect may be multiplied by CFG. [recipe/arch/ideogram4.rs:182](../../backend/src/recipe/arch/ideogram4.rs#L182).
- <a id="recipe-16"></a>**RECIPE-16** ~ likely. Krea 2 RAW ships with CFG 1 and 52 steps and no negative, which is probably under-guided. [content/blueprints/krea2-raw/manifest.json](../../content/blueprints/krea2-raw/manifest.json).
- <a id="recipe-17"></a>**RECIPE-17** ✔. Flux Schnell gets the Dev sampling shift and a Guidance slider that does nothing. [recipe/arch/flux.rs:98](../../backend/src/recipe/arch/flux.rs#L98).
- <a id="recipe-18"></a>**RECIPE-18** ✔. Chroma, Flux.2 and SD3.5 defaults differ from the official ComfyUI templates (scheduler, guidance, Turbo at CFG 1.2). [content/blueprints/chroma/manifest.json](../../content/blueprints/chroma/manifest.json).
- <a id="bp-5"></a>**BP-5** ✔. A later Official Blueprint with the same id as a Mine one hides the Official one and locks the user's pack out of editing. [blueprints/list.rs:30](../../backend/src/blueprints/list.rs#L30).
- <a id="bp-15"></a>**BP-15** ✔. Prompt Tools install failures send no error event, so the frontend's error toast never fires. [prompt_tools/ensure.rs:21](../../backend/src/prompt_tools/ensure.rs#L21), [download_manager/worker.rs:62](../../backend/src/download_manager/worker.rs#L62).
- <a id="bp-16"></a>**BP-16** ✔. The list and load paths validate manifests differently, so a renamed folder makes a ghost row that can't be opened or deleted. Parse errors only go to `eprintln`. [blueprints/list.rs:141](../../backend/src/blueprints/list.rs#L141).
- <a id="bp-18"></a>**BP-18** ~ likely. A Blueprint with a missing local-only file "installs" successfully and is never ready. [blueprints/install.rs:81](../../backend/src/blueprints/install.rs#L81).
- <a id="bp-23"></a>**BP-23** ✔. Prompt cleanup drops real paragraphs starting "Note…" or "Important…", and the style prompt has the typo "andwardrobe". [prompt_tools/run.rs:52](../../backend/src/prompt_tools/run.rs#L52), [prompts.rs:151](../../backend/src/prompt_tools/prompts.rs#L151).
- <a id="bp-30"></a>**BP-30** ✔. Model file listing follows junctions (loops) and fails completely on one unreadable folder. [blueprints/models_fs.rs:29](../../backend/src/blueprints/models_fs.rs#L29).
- <a id="store-2"></a>**STORE-2, IPC-10** ✔. Host listeners leak under React StrictMode and hot reload because listening is async and cleanup is sync. Dev-only double events. [host-listeners.ts:16](../../frontend/components/studio/bootstrap/host-listeners.ts#L16).
- <a id="store-7"></a>**STORE-7, IPC-8, E2E-10** ✔. The first job-queue load doesn't set "generating" or the active job, so after a restart with a running job the studio looks idle. [host-listeners-jobs.ts:86](../../frontend/components/studio/bootstrap/host-listeners-jobs.ts#L86).
- <a id="store-12"></a>**STORE-12, WORK-14, UX-6** ✔. A failed "Add to queue" sets "generating" to false while another job is still running. [slices/generation.ts:213](../../frontend/components/studio/slices/generation.ts#L213).
- <a id="store-13"></a>**STORE-13** ~ likely. Generate can bring back a stale active-job id after a fast-failing job. [slices/generation.ts:207](../../frontend/components/studio/slices/generation.ts#L207).
- <a id="store-16"></a>**STORE-16, WORK-26** ✔. Session edits made in the last 400 ms before closing are lost; nothing flushes on close. [slices/session-persist.ts:34](../../frontend/components/studio/slices/session-persist.ts#L34).
- <a id="store-19"></a>**STORE-19** ~ likely. Cross-tab "Reuse settings" can land on the wrong Blueprint because the tab lags navigation. Theoretical until video/audio exist. [slices/gallery.ts:155](../../frontend/components/studio/slices/gallery.ts#L155).
- <a id="work-21"></a>**WORK-21** ✔. The Refine model menu shows the first model when the stored id is unknown, while the stale id is still sent. [refine-derived.ts:34](../../frontend/components/workspace/refine-derived.ts#L34).
- <a id="ipc-17"></a>**IPC-17** ✔. If respawn fails, Resume leaves a "queued" job with no worker. [commands/jobs.rs:148](../../backend/src/commands/jobs.rs#L148).
- <a id="e2e-24"></a>**E2E-24** ~ likely. At startup, rebuilt jobs and the automatic runtime upgrade can collide. [lib.rs:147](../../backend/src/lib.rs#L147).
- <a id="gapclass-6"></a>**GAPCLASS-6** ✔. The default library (models, runtimes, gallery) sits in _Roaming_ AppData, which hurts roaming-profile and domain users. [app_paths.rs:144](../../backend/src/app_paths.rs#L144).
- <a id="gapclass-7"></a>**GAPCLASS-7** ~ likely. `git clone` has no timeout and credential prompts are left on, so a bad URL can freeze the download worker or pop a GitHub sign-in. [upscale/nodes.rs:385](../../backend/src/upscale/nodes.rs#L385), [blueprints/install.rs:231](../../backend/src/blueprints/install.rs#L231).
- <a id="gapfile-4"></a>**GAPFILE-4** ~ likely. "Reveal in folder" passes a `\\?\` path to `explorer /select,`, which likely opens the wrong folder. [commands/gallery.rs:198](../../backend/src/commands/gallery.rs#L198), [blueprints/paths.rs:79](../../backend/src/blueprints/paths.rs#L79).
- <a id="tools-4"></a>**TOOLS-4** ✔. Editing Graphic-design fields has no effect on what is copied or sent. [image-to-prompt-panel.tsx:160](../../frontend/components/tools/image-to-prompt-panel.tsx#L160).
- <a id="tools-15"></a>**TOOLS-15** ✔. Paste and drop still change the image while a caption job is running. [image-to-prompt-panel.tsx:132](../../frontend/components/tools/image-to-prompt-panel.tsx#L132).
- <a id="tools-30"></a>**TOOLS-30** ✔. A file named without a dot gets the extension "photo", and HEIC/AVIF/BMP drops fail later in the GPU queue. [image-to-prompt-panel.tsx:44](../../frontend/components/tools/image-to-prompt-panel.tsx#L44).
- <a id="install-10"></a>**INSTALL-10** ✔. Confirming the CivitAI token skips the HF-token and gated-terms checks. [slices/settings.ts:323](../../frontend/components/studio/slices/settings.ts#L323).
- <a id="install-14"></a>**INSTALL-14** ✔. The Models library's "busy" state gets stuck after a cancel or token prompt, and its listeners leak. [models-library-dialog.tsx:58](../../frontend/components/libraries/models-library-dialog.tsx#L58).
- <a id="install-22"></a>**INSTALL-22** ✔. Speed and ETA freeze at their last value when a transfer stalls. [download-speed.ts:24](../../frontend/components/studio/bootstrap/download-speed.ts#L24).
- <a id="install-23"></a>**INSTALL-23** ✔. With no architecture set, the LoRA picker's installing/queued state breaks, and install and readiness pick different variants. [lora-picker-dialog.tsx:57](../../frontend/components/libraries/lora-picker-dialog.tsx#L57).
- <a id="shell-5"></a>**SHELL-5** ~ likely. Editing a Blueprint whose architecture is an alias (`sd3`) silently switches it to Z-Image. [use-recipe-blueprint-form.ts:82](../../frontend/components/creator/use-recipe-blueprint-form.ts#L82).
- <a id="shell-21"></a>**SHELL-21** ~ likely. The fullscreen toggle isn't safe against a fast double F11, and the maximize memory is per titlebar instance. [titlebar.tsx:134](../../frontend/components/shell/titlebar.tsx#L134).
- <a id="shell-27"></a>**SHELL-27** ✔. The Downloads page reads localStorage in its first render, which causes a hydration mismatch on reload. [downloads/page.tsx:37](../../frontend/app/%28studio%29/downloads/page.tsx#L37).

---

## 5. Security & privacy

**The big picture:** the app trusts the webview (no CSP, one big permission that covers about 90 commands), trusts manifests (paths, URLs and custom-node repos are used almost as-is), and trusts the network (nothing is checksummed). That is fine while every Blueprint is written by you or the user. It stops being fine as soon as Blueprints or LoRAs are shared (the plan names a Registry). Fix the medium items before anything that imports someone else's manifest.

<a id="dl-1"></a>

#### DL-1, SEC-5, E2E-4 (medium): the CivitAI API key leaks into saved error messages and the UI · ✔ verified

- **Where:** [backend/src/providers/civitai.rs:66](../../backend/src/providers/civitai.rs#L66), [backend/src/download/http.rs:39](../../backend/src/download/http.rs#L39), [http.rs:52](../../backend/src/download/http.rs#L52), [backend/src/download/transfer.rs:31](../../backend/src/download/transfer.rs#L31), [backend/src/download_manager/worker.rs:282](../../backend/src/download_manager/worker.rs#L282), [frontend/components/libraries/download-history-list.tsx:28](../../frontend/components/libraries/download-history-list.tsx#L28)
- **What happens:** The download URL carries `?token=<key>`, and every error message, reqwest error and progress event includes that URL. A 401 from an expired key, or a Wi-Fi drop, saves the key in plain text in SQLite and shows it in the Downloads history tooltip.
- **Why it matters:** This undoes the keyring work. The key ends up in screenshots and bug reports.
- **Fix:** Use the cleaned URL for every message and event, call `reqwest::Error::without_url()`, and add a test that a failed CivitAI download never contains `token=`.

<a id="dl-2"></a>

#### DL-2, SEC-1 (medium): the Hugging Face token goes to any URL that merely _contains_ "hf.co" or "huggingface.co" · ✔ verified

- **Where:** [backend/src/providers/huggingface.rs:11](../../backend/src/providers/huggingface.rs#L11), [backend/src/providers/mod.rs:40](../../backend/src/providers/mod.rs#L40), [mod.rs:85](../../backend/src/providers/mod.rs#L85), [backend/src/download/http.rs:29](../../backend/src/download/http.rs#L29)
- **What happens:** Detection is a substring check, not a host check. `https://evil.example/x?src=huggingface.co`, or any host ending in `hf.com`, gets `Authorization: Bearer <HF token>`. That includes the `HF_TOKEN` environment variable.
- **Fix:** Parse the URL and match the host exactly, as `frontend/lib/hf.ts` already does. Require https.

<a id="bp-6"></a>

#### BP-6, SEC-2 (medium): "open in browser" runs URLs through `cmd /C start`, so `&` runs a command · ✔ verified

- **Where:** [backend/src/commands/util.rs:132](../../backend/src/commands/util.rs#L132), [frontend/lib/hf.ts:10](../../frontend/lib/hf.ts#L10), [frontend/components/dialogs/gated-model-dialog.tsx:81](../../frontend/components/dialogs/gated-model-dialog.tsx#L81)
- **What happens:** The gated-model dialog builds a link from a manifest URL. A path like `https://huggingface.co/a&calc&/b/…` starts `calc` when clicked. Ordinary URLs with `&` in the query get cut off.
- **Fix:** Use `ShellExecuteW` or tauri-plugin-opener. Never go through `cmd.exe`.

<a id="sec-3"></a>

#### SEC-3, BP-7, RECIPE-11 (medium): model-path checks miss Windows root-relative and drive-relative paths · ✔ verified

- **Where:** [backend/src/blueprints/install.rs:271](../../backend/src/blueprints/install.rs#L271), [backend/src/download_manager/plan.rs:190](../../backend/src/download_manager/plan.rs#L190), [backend/src/loras/catalog.rs:72](../../backend/src/loras/catalog.rs#L72), [backend/src/loras/install.rs:29](../../backend/src/loras/install.rs#L29)
- **What happens:** The checks only reject `..` and `is_absolute()`. On Windows, `\Users\me\…\Startup` and `C:foo` aren't "absolute", but `join` with them escapes the models folder. `:` in filenames (alternate data streams) isn't rejected either. A shared manifest could drop a file into the Startup folder.
- **Fix:** One shared `safe_relative_path()` that allows only `Normal` path components and rejects `:`, plus a canonical-parent-inside-root check, used everywhere.

<a id="sec-4"></a>

#### SEC-4 (medium): uninstall deletes whatever path a manifest names, with no checks at all · ✔ verified

- **Where:** [backend/src/blueprints/uninstall.rs:23](../../backend/src/blueprints/uninstall.rs#L23), [uninstall.rs:84](../../backend/src/blueprints/uninstall.rs#L84), [backend/src/loras/uninstall.rs:53](../../backend/src/loras/uninstall.rs#L53), [backend/src/blueprints/crud.rs:233](../../backend/src/blueprints/crud.rs#L233)
- **What happens:** A manifest with `"path": "C:\\Users\\me\\Documents", "filename": "thesis.docx"` deletes that file on Uninstall or Delete. Even `..` works here. Delete runs the cleanup automatically.
- **Fix:** Use the same validator before any delete. Only delete files the app recorded as downloaded.

<a id="sec-10"></a>

#### SEC-10, GEN-13, IPC-5, IPC-4, DL-23 (medium): unused IPC commands that can write or delete any file are still allowed · ✔ verified

- **Where:** [backend/permissions/host.toml](../../backend/permissions/host.toml), [backend/src/commands/gallery.rs:103](../../backend/src/commands/gallery.rs#L103), [gallery.rs:135](../../backend/src/commands/gallery.rs#L135), [backend/src/commands/downloads.rs:21](../../backend/src/commands/downloads.rs#L21), [backend/src/commands/jobs.rs:18](../../backend/src/commands/jobs.rs#L18), [frontend/lib/host/downloads.ts:9](../../frontend/lib/host/downloads.ts#L9)
- **What happens:** These are all still allowed, though no screen calls them:
  - `add_gallery_item` saves any path. `delete_gallery_item` then deletes it, with no inside-gallery check (Reveal and Copy have one). Together that is an arbitrary file delete.
  - `download_url` writes any URL to disk on the main thread, with the same path-check gap as SEC-3.
  - `create_job` and `update_job_status` let the UI write any job state.
    The risk is any script running in the webview.
- **Fix:** Remove these commands and their allowlist entries. Make gallery delete check that paths are inside `gallery/` or `previews/`.

<a id="bp-26"></a>

#### BP-26, SEC-11, IPC-25 (medium): no Content-Security-Policy, plus an unused webview permission · ✔ verified

- **Where:** [backend/tauri.conf.json:27](../../backend/tauri.conf.json#L27), [backend/capabilities/default.json:5](../../backend/capabilities/default.json#L5)
- **What happens:** `"csp": null`. Any future XSS (a markdown renderer, a crafted error string, a bad npm package) gets every command. The capability also grants `allow-create-webview-window` and names the unused `creator-comfy` window, which loads third-party ComfyUI JavaScript.
- **Fix:** Set a strict CSP (`default-src 'self'; img-src 'self' asset: http://asset.localhost data: blob:; connect-src ipc: http://ipc.localhost`). Drop the unused permission and window.

<a id="sec-9"></a>

#### SEC-9 (medium): manifest `customNodes` are git-cloned from any URL at the branch tip, with no pin and no prompt · ✔ verified

- **Where:** [backend/src/blueprints/install.rs:205](../../backend/src/blueprints/install.rs#L205), [backend/src/download_manager/plan.rs:178](../../backend/src/download_manager/plan.rs#L178), [backend/src/pins.rs:79](../../backend/src/pins.rs#L79)
- **What happens:** This contradicts the app's own "never default-branch tip" rule. ComfyUI runs that Python at next start. There is no `--` before the URL and `:` isn't rejected in names. No shipped manifest uses this today.
- **Fix:** Remove it from user manifests, or require `{repo, commit}` plus a clear "this Blueprint runs third-party code" confirm.

<a id="dl-26"></a>

#### DL-26, SEC-6, COMFY-11, RECIPE-13, BP-9, SHELL-13 (medium): nothing downloaded is checksummed · ✔ verified

- **Where:** [backend/src/download_manager/plan.rs:255](../../backend/src/download_manager/plan.rs#L255), [backend/src/download/transfer.rs:173](../../backend/src/download/transfer.rs#L173), [backend/src/comfy/install_archive.rs:105](../../backend/src/comfy/install_archive.rs#L105), [backend/src/comfy/manager.rs:52](../../backend/src/comfy/manager.rs#L52), [backend/src/comfy/vc_redist.rs:197](../../backend/src/comfy/vc_redist.rs#L197), [backend/src/loras/types.rs:8](../../backend/src/loras/types.rs#L8), [frontend/lib/creator-arches.ts:75](../../frontend/lib/creator-arches.ts#L75), [docs/PLAN.md:271](../../docs/PLAN.md#L271)
- **What happens:**
  - Nothing is checked against a hash: the 2 GB ComfyUI portable (which then runs as you), `get-pip.py`, `vc_redist.exe` (run with `/quiet`), node zips, and every model. No shipped manifest has a `sha256`, and LoRA and upscaler entries have no field for one.
  - "Pinned" means the URL, not the bytes.
  - The archive is "complete" if it is over 1.5 GB, so a same-size corrupt archive keeps failing extraction forever.
  - Shared filenames (`ae.safetensors` from four URLs, `clip_l` and `qwen_image_vae` from two) are fetched from different sources. They are probably identical, but that is never checked.
  - Pony comes from a third-party mirror. PLAN.md promises "resume+checksum".
- **Fix:** Pin SHA-256 hashes next to the runtime URLs and check them before extract or run. Add `sha256` to Official manifests (CI can compute them). Point shared files at one canonical URL. Check the Authenticode signature on `vc_redist`.

**Low**

- <a id="sec-7"></a>**SEC-7, COMFY-24** ~ likely. ComfyUI-Manager is forced on (`--enable-manager`), adding unauthenticated "install node" endpoints on localhost. The only feature that would use it is the dead Creator window. Drop it, or set Manager to its strict security level. [comfy/process.rs:89](../../backend/src/comfy/process.rs#L89), [comfy/manager.rs:12](../../backend/src/comfy/manager.rs#L12).
- <a id="sec-12"></a>**SEC-12** ✔. The asset protocol can read the _whole_ data folder (DB included), and the folder picker accepts a drive root, which then makes the whole drive readable. The static `$APPDATA/**` scope points at a folder the app never uses. [lib.rs:124](../../backend/src/lib.rs#L124), [app_paths.rs:374](../../backend/src/app_paths.rs#L374).
- <a id="dl-27"></a>**DL-27, SEC-17** ✔. A keyring read error quietly drops the token. Environment-variable tokens (`HF_TOKEN`, `CIVITAI_API_KEY`) are used while Settings says "not set", and Clear can't stop them. [download/controls.rs:70](../../backend/src/download/controls.rs#L70), [providers/huggingface.rs:24](../../backend/src/providers/huggingface.rs#L24).
- <a id="bp-22"></a>**BP-22, TOOLS-14, SEC-18, E2E-30** ✔. Image-to-Prompt uploads are kept forever, both in `prompt-tools/` and in `ComfyUI/input/`. Any 1–8 character extension is accepted. Personal photos pile up in hidden folders. [prompt_tools/io.rs:26](../../backend/src/prompt_tools/io.rs#L26), [io.rs:62](../../backend/src/prompt_tools/io.rs#L62).
- <a id="sec-19"></a>**SEC-19** ✔. Saved PNGs embed the full prompt and graph, with no opt-out (`--disable-metadata`). [comfy/process.rs:75](../../backend/src/comfy/process.rs#L75).
- <a id="sec-20"></a>**SEC-20** ✔. 7z extraction doesn't block root- or drive-prefixed entry names (`..` is blocked by the library). [comfy/install_archive.rs:66](../../backend/src/comfy/install_archive.rs#L66).
- <a id="sec-22"></a>**SEC-22** ✔. The node "at pin" check matches SHA prefixes in both directions, so a one-character marker counts as a match. [upscale/nodes.rs:70](../../backend/src/upscale/nodes.rs#L70).
- <a id="recipe-9"></a>**RECIPE-9** ~ likely. The LoRA resolver trusts any filename the client sends and skips the architecture and installed checks. Only reachable with crafted IPC. [loras/user.rs:140](../../backend/src/loras/user.rs#L140).
- <a id="comfy-27"></a>**COMFY-27** ✔. The junction is made with `cmd /C mklink /J` on unescaped paths, so a profile name containing `&` breaks it. Use a native API. [comfy/paths.rs:362](../../backend/src/comfy/paths.rs#L362).
- <a id="dl-5"></a>**DL-5** ✔. A file that failed its checksum stays on disk and is marked done on the next try without being checked. No shipped manifest has a hash yet. [download/transfer.rs:173](../../backend/src/download/transfer.rs#L173), [download_manager/steps.rs:81](../../backend/src/download_manager/steps.rs#L81).
- <a id="bp-14"></a>**BP-14, SHELL-28, SEC-23** ✔. The dead Creator-ComfyUI window path is still wired up: four commands, a localhost capture listener answering `Access-Control-Allow-Origin: *`, and the capability entry. About 1,100 lines that nothing calls. Delete it. [creator/window.rs:13](../../backend/src/creator/window.rs#L13), [creator/window.rs:91](../../backend/src/creator/window.rs#L91), [commands/creator.rs:11](../../backend/src/commands/creator.rs#L11).
- <a id="build-12"></a>**BUILD-12** ✔. `docs/local-sign.md` tells testers to import a self-signed cert into the machine's _Trusted Root_ store. Only TrustedPeople is needed. [docs/local-sign.md:7](../local-sign.md#L7).
- Privacy note: every catalog listing sends anonymous HEAD probes to Hugging Face and CivitAI ([SEC-13](#sec-13), under Performance).

---

## 6. UX and UI

Grouped by screen. "(M)" means medium; everything without a tag is low. Medium items that are really bugs ([WORK-1](#work-1), [WORK-5](#work-5), [STORE-24](#store-24) and others) are in section 4.

### 6.1 First run, setup and data folder

- <a id="install-4"></a>**INSTALL-4, DL-12 (M)** ✔. **There is no free-disk check anywhere.** Storage says "Minimum 50GB" but never checks. Downloads start without comparing size to free space. A full disk shows the raw "There is not enough space on the disk. (os error 112)" after an hour, and leaves a partial file. Fix: return free/total bytes with `DataDirInfo`, warn under 50 GB, check before each download, and show a friendly message. [onboarding-overlay.tsx:940](../../frontend/components/shell/onboarding-overlay.tsx#L940), [download/transfer.rs:142](../../backend/src/download/transfer.rs#L142).
- <a id="install-8"></a>**INSTALL-8, UX-11 (M)** ✔. **No "fits your GPU" or download-size guidance.** First-run Blueprint cards show no size or VRAM, and Flux.2 Dev (16 GB VRAM) is "Recommended" to an 8 GB user. The picker shows "≥16 GB" as plain text and never compares it with the detected GPU. Fix: add "Fits your GPU / Needs more VRAM" badges, pick recommendations from detected VRAM, show sizes, and build the VRAM text from the manifest. [first-run/helpers.ts:37](../../frontend/lib/first-run/helpers.ts#L37), [blueprint-picker-dialog.tsx:354](../../frontend/components/libraries/blueprint-picker-dialog.tsx#L354).
- <a id="install-5"></a>**INSTALL-5 (M)** ✔. **The Install step has no Back, Pause, Cancel or "change Blueprint".** The overlay also hides the Downloads page, and after a restart the same download resumes. Fix: add Pause/Resume and "Change Blueprint" (cancel the Blueprint job; ComfyUI can carry on). [onboarding-overlay.tsx:654](../../frontend/components/shell/onboarding-overlay.tsx#L654).
- <a id="install-7"></a>**INSTALL-7 (M)** ✔. **The hardware check flags normal 16 GB RAM / 8 GB VRAM PCs as under-powered.** Windows reports about 15.6 GiB, and some 8 GB cards report 8188 MiB. Fix: use `GetPhysicallyInstalledSystemMemory`, or allow a tolerance. [first-run/helpers.ts:200](../../frontend/lib/first-run/helpers.ts#L200), [commands/util.rs:77](../../backend/src/commands/util.rs#L77).
- <a id="comfy-18"></a>**COMFY-18 (M)** ✔. **Every Intel-iGPU + NVIDIA laptop has to pick a GPU by hand.** Meanwhile an Intel-UHD-only PC silently downloads the Intel build it can't run, and older AMD cards aren't checked either. Fix: prefer the discrete card, and only ask when there are two discrete vendors. Flag unsupported hardware _before_ downloading. [gpu/detect.rs:146](../../backend/src/gpu/detect.rs#L146), [gpu/portable.rs:62](../../backend/src/gpu/portable.rs#L62).
- <a id="comfy-17"></a>**COMFY-17 (M)** ✔. **Every start runs an `import torch` probe (seconds).** On a DLL error it runs the VC++ installer with no timeout, which can raise a surprise admin (UAC) prompt. AMD and Intel users are then told to "install NVIDIA drivers inside the VM". Fix: probe once per install, write vendor-specific messages, and ask before running the installer. [comfy/process.rs:34](../../backend/src/comfy/process.rs#L34), [comfy/process.rs:121](../../backend/src/comfy/process.rs#L121), [comfy/vc_redist.rs:211](../../backend/src/comfy/vc_redist.rs#L211).
- <a id="comfy-14"></a>**COMFY-14 (M)** ✔. **The data-folder destination isn't checked.** A folder _inside_ the current library (it then copies itself into itself), too little space, FAT32 (files over 4 GB fail) and OneDrive folders are all accepted. Progress is per top-level folder, so "Moving models…" can sit for an hour. Fix: reject nested targets, check space and filesystem, warn about OneDrive, and show byte progress. [app_paths.rs:374](../../backend/src/app_paths.rs#L374).
- <a id="install-9"></a>**INSTALL-9.** Progress is per job and resets between ComfyUI and the Blueprint. Long Python and extension steps show an empty bar, and percentages flicker with two decimals. [onboarding-install-progress.tsx:196](../../frontend/components/shell/onboarding-install-progress.tsx#L196), [download-progress.ts:63](../../frontend/components/libraries/download-progress.ts#L63).
- <a id="install-19"></a>**INSTALL-19.** The ComfyUI install waits until the _last_ wizard step, though storage and GPU are known earlier. That is minutes of avoidable waiting. [first-run/plan-install.ts:9](../../frontend/lib/first-run/plan-install.ts#L9).
- <a id="install-20"></a>**INSTALL-20.** The setup overlay can disappear before the extension step finishes, because configure marks the runtime "ready" early. [first-run/helpers.ts:127](../../frontend/lib/first-run/helpers.ts#L127).
- <a id="install-28"></a>**INSTALL-28** ~ likely. The splash's 20 s safety timer can briefly show the un-set-up studio on slow GPU detection. [startup-overlay.tsx:12](../../frontend/components/shell/startup-overlay.tsx#L12).
- <a id="ux-37"></a>**UX-37.** First-run asks for a Hugging Face token even though gated Blueprints are hidden there. Skip that step. [onboarding-overlay.tsx:476](../../frontend/components/shell/onboarding-overlay.tsx#L476).
- <a id="install-26"></a>**INSTALL-26.** On mixed-GPU PCs, "Recommended" is chosen by VRAM, so AMD can beat the tested NVIDIA path. There is no "experimental" note for AMD or Intel. [gpu-vendor-dialog.tsx:158](../../frontend/components/dialogs/gpu-vendor-dialog.tsx#L158).
- <a id="install-11"></a>**INSTALL-11.** The token and GPU dialogs give no feedback when saving fails (unhandled rejection). The GPU dialog can't be dismissed, so the user is stuck. [token-dialog.tsx:50](../../frontend/components/dialogs/token-dialog.tsx#L50), [gpu-vendor-dialog.tsx:71](../../frontend/components/dialogs/gpu-vendor-dialog.tsx#L71).
- <a id="install-12"></a>**INSTALL-12.** Tokens and gated-model access are never checked. "I've accepted" just sets a flag, and the terms dialog returns on every install. Mistakes show up as late 401/403 failures. [slices/settings.ts:263](../../frontend/components/studio/slices/settings.ts#L263).

### 6.2 Errors and feedback

- <a id="gen-10"></a>**GEN-10, UX-3 (M)** ✔. **Raw host and ComfyUI errors reach users.** That means escaped JSON, Python tracebacks, `node_errors`, and the raw text of a 400. Nothing turns out-of-memory into "your GPU ran out of memory, try a smaller size", and there is no "Open logs" or "Copy diagnostics" anywhere. Fix: sort errors into known kinds (OOM, missing node, missing model, port in use) with a suggested action. Keep the raw text in the log only. [generate/wait.rs:361](../../backend/src/generate/wait.rs#L361), [generate/api.rs:23](../../backend/src/generate/api.rs#L23), [host-listeners-jobs.ts:38](../../frontend/components/studio/bootstrap/host-listeners-jobs.ts#L38), [lib/notify.ts:21](../../frontend/lib/notify.ts#L21).
- <a id="store-5"></a>**STORE-5 (M)** ✔. **The "Starting runtime" spinner toast never goes away after a failed start**, and the quiet auto-start shows it anyway. Fix: change the same toast id to an error, or dismiss it. [host-listeners-runtime.ts:56](../../frontend/components/studio/bootstrap/host-listeners-runtime.ts#L56), [lib/notify.ts:36](../../frontend/lib/notify.ts#L36).
- <a id="vis-5"></a>**VIS-5 (M)** ✔. **Toasts render _under_ the onboarding and data-move overlays.** During a long move, "Can't close yet" is invisible, so the user may kill the app mid-move, which is exactly what the message is meant to prevent. Fix: put toasts above every overlay, and name the z-index layers. [toast.tsx:76](../../frontend/components/ui/toast.tsx#L76), [data-dir-move-overlay.tsx:40](../../frontend/components/shell/data-dir-move-overlay.tsx#L40), [titlebar.tsx:195](../../frontend/components/shell/titlebar.tsx#L195).
- <a id="store-14"></a>**STORE-14.** Every error shares one toast id, and so does every success. Two quick failures show only the last, and a repeating error never times out. [lib/notify.ts:21](../../frontend/lib/notify.ts#L21).

### 6.3 Downloads

- <a id="dl-11"></a>**DL-11, E2E-20, INSTALL-13, UX-19 (M)** ✔. **No automatic retry, and no Retry button in history.** One Wi-Fi blip, a 30 s read stall or a 429 fails a 20 GB install. To retry, the user has to find the right picker. The banner also nags every user who skipped CivitAI. Fix: retry network errors with backoff (resume already keeps progress), add Retry and "Clear finished" to history rows, and show the CivitAI warning only when it matters. [download/transfer.rs:150](../../backend/src/download/transfer.rs#L150), [download_manager/worker.rs:276](../../backend/src/download_manager/worker.rs#L276), [download-history-list.tsx:21](../../frontend/components/libraries/download-history-list.tsx#L21), [downloads/page.tsx:52](../../frontend/app/%28studio%29/downloads/page.tsx#L52).
- <a id="dl-19"></a>**DL-19, SHELL-11, E2E-15 (M)** ✔. **Pasting a Hugging Face `…/blob/main/x.safetensors` link** (the one people copy from the site) saves fine. It then downloads an HTML page and fails with "auth/gate page?", which points at tokens instead of the URL. Fix: rewrite `/blob/` to `/resolve/` in the shared URL cleaner. [providers/huggingface.rs:41](../../backend/src/providers/huggingface.rs#L41), [recipe-form-helpers.ts:41](../../frontend/components/creator/recipe-form-helpers.ts#L41).
- <a id="dl-21"></a>**DL-21, IPC-11, STORE-10.** Pause, cancel and failures all say "Download complete" (`done: true` is sent with an error). Every download, including LoRAs and Blueprints, overwrites the ComfyUI card's status text. [download/transfer.rs:122](../../backend/src/download/transfer.rs#L122), [host-listeners-download.ts:45](../../frontend/components/studio/bootstrap/host-listeners-download.ts#L45).
- <a id="install-21"></a>**INSTALL-21, SHELL-26.** ETAs show "~0h 55m" and "~1h 60m", and durations show "1m 60s". [lib/format.ts:10](../../frontend/lib/format.ts#L10).

### 6.4 Image studio (prompt bar, rails, stage, gallery)

- <a id="work-9"></a>**WORK-9, UX-18, E2E-22 (M)** ✔. **LoRAs and upscale models that aren't installed are still sent.** Each queued job waits its turn, then fails with "LoRA '…' is not installed". Uninstalling a LoRA leaves it on the stack. Fix: check readiness before submitting, offer "Install first", and remove uninstalled LoRAs from the stack. [generate-lane/plan-submit.ts:6](../../frontend/lib/generate-lane/plan-submit.ts#L6), [generate-lane/payload.ts:27](../../frontend/lib/generate-lane/payload.ts#L27), [loras/user.rs:152](../../backend/src/loras/user.rs#L152), [upscale/compile.rs:28](../../backend/src/upscale/compile.rs#L28).
- <a id="work-11"></a>**WORK-11 (M)** ✔. **After every generation, the image on stage isn't highlighted in the gallery**, and "Reveal" opens the folder instead of the file. A second click on a tile empties the stage. [gallery-panel.tsx:313](../../frontend/components/workspace/gallery-panel.tsx#L313), [slices/gallery.ts:74](../../frontend/components/studio/slices/gallery.ts#L74).
- <a id="work-17"></a>**WORK-17, UX-14, VIS-17 (M)** ✔. **No keyboard shortcuts for the core loop.** No Ctrl+Enter to generate, no arrow keys in the gallery or lightbox, no Delete, no Esc to cancel. The live announcement says "On the lane". [prompt-bar.tsx:128](../../frontend/components/workspace/prompt-bar.tsx#L128), [gallery-panel.tsx:78](../../frontend/components/workspace/gallery-panel.tsx#L78), [image-lightbox.tsx:279](../../frontend/components/workspace/image-lightbox.tsx#L279).
- <a id="work-13"></a>**WORK-13, UX-5.** LoRA and Refine are locked while _anything_ is queued, though values are captured per job and every other control stays editable. [advanced-controls.tsx:343](../../frontend/components/workspace/advanced-controls.tsx#L343).
- <a id="work-12"></a>**WORK-12** ~ likely. On-canvas progress is a 1 px line. Upscale and queue stage messages are thrown away, and the old image stays on stage until the first preview arrives. [prompt-bar.tsx:163](../../frontend/components/workspace/prompt-bar.tsx#L163), [apply-progress.ts:26](../../frontend/lib/generate-lane/apply-progress.ts#L26).
- <a id="work-16"></a>**WORK-16.** "Use seed from last gallery image" uses the newest image, not the selected one. Reusing settings locks the seed without saying so. [select-catalog.ts:221](../../frontend/components/studio/selectors/select-catalog.ts#L221).
- <a id="work-7"></a>**WORK-7** ~ likely. Picking a Blueprint resets its settings to defaults, which is by design. But the saved session has no Blueprint id, so it can restore onto the wrong one. [blueprint-session/pick.ts:6](../../frontend/lib/blueprint-session/pick.ts#L6), [blueprint-session/types.ts:4](../../frontend/lib/blueprint-session/types.ts#L4).
- <a id="recipe-19"></a>**RECIPE-19.** Ultimate SD Upscale always uses 512 px tiles, even for 1024-native models, which risks seams. [recipe/upscale_tail.rs:172](../../backend/src/recipe/upscale_tail.rs#L172).
- <a id="ux-23"></a>**UX-23.** The empty stage is just a giant "IMAGE STUDIO" title. Show a few example prompts and a hint instead. [media-stage.tsx:66](../../frontend/components/studio/media-stage.tsx#L66).
- <a id="ux-22"></a>**UX-22.** Queue chips all read "Krea 2 Turbo · Waiting", with no prompt snippet and no ETA. [sortable-chip.tsx:116](../../frontend/components/jobs/sortable-chip.tsx#L116).
- <a id="shell-10"></a>**SHELL-10, UX-8, VIS-13.** The Video and Audio tabs open a dead copy of the image studio, with an image icon and a disabled prompt. Hide them or show a proper "Coming later" page. [studio-tabs.ts:10](../../frontend/components/studio/studio-tabs.ts#L10), [media-stage.tsx:68](../../frontend/components/studio/media-stage.tsx#L68).
- <a id="bp-29"></a>**BP-29.** Spellcheck is English-only (despite the comment), and its full queue can block. [spellcheck.rs:56](../../backend/src/spellcheck.rs#L56).

### 6.5 Job queue and history

- <a id="tools-6"></a>**TOOLS-6, UX-15, VIS-15 (M)** ✔. **"Clear queue" cancels every job, including the one running, in one unconfirmed click.** It sits right next to "Open full queue". It clears the UI before the backend answers, with no rollback. Fix: confirm when a job is running or more than one is queued, and offer "Clear waiting" separately. [job-queue-rail.tsx:171](../../frontend/components/jobs/job-queue-rail.tsx#L171), [use-job-queue-actions.ts:19](../../frontend/components/jobs/use-job-queue-actions.ts#L19).
- <a id="tools-8"></a>**TOOLS-8 (M)** ✔. **Pausing one job silently stops the whole queue.** Other chips still say "Waiting". Fix: let later jobs pass a paused one, or label them "Blocked by paused job". [sortable-chip.tsx:107](../../frontend/components/jobs/sortable-chip.tsx#L107), [comfy_queue.rs:286](../../backend/src/comfy_queue.rs#L286).
- <a id="tools-5"></a>**TOOLS-5.** Deleting a history row always deletes its image too, though the backend supports keeping it. Shift-click skips the confirm. [job-queue-expand-dialog.tsx:127](../../frontend/components/jobs/job-queue-expand-dialog.tsx#L127).
- <a id="tools-12"></a>**TOOLS-12.** History load errors are swallowed and shown as "No finished jobs yet". The first open flashes the same text. [job-queue-expand-dialog.tsx:77](../../frontend/components/jobs/job-queue-expand-dialog.tsx#L77).

### 6.6 Prompt Tools

- <a id="bp-12"></a>**BP-12 (M)** ✔. **The first run after install waits about 40 seconds for nodes that can never appear**, then restarts ComfyUI. That is because nothing restarts ComfyUI after the Download Manager installs the node. Fix: restart when a managed node was just installed. Fail fast when `/object_info` lacks the class. [prompt_tools/ensure.rs:186](../../backend/src/prompt_tools/ensure.rs#L186).
- <a id="tools-16"></a>**TOOLS-16, TOOLS-17, UX-12, VIS-28.** The "Paste" button only shows a _success_ toast saying "Press Ctrl+V". The gallery picker shows only the newest 24 images. The drop zone gives no feedback. [image-to-prompt-panel.tsx:251](../../frontend/components/tools/image-to-prompt-panel.tsx#L251), [image-to-prompt-panel.tsx:277](../../frontend/components/tools/image-to-prompt-panel.tsx#L277).
- <a id="tools-18"></a>**TOOLS-18, UX-24.** The prompt bar's Enhance silently cancels a running enhance and wipes the previous draft and result. Enhance and From-image both take you to a full Tools page, and "Use in Studio" overwrites the prompt with no undo. [slices/ui.ts:182](../../frontend/components/studio/slices/ui.ts#L182), [slices/tools.ts:175](../../frontend/components/studio/slices/tools.ts#L175).
- <a id="bp-21"></a>**BP-21.** Both tools use a fixed seed of 1, so "Enhance again" returns the same text. [prompt_tools/workflows.rs:38](../../backend/src/prompt_tools/workflows.rs#L38).
- <a id="tools-20"></a>**TOOLS-20.** Status messages go to whichever tool is busy, not the job that sent them. [slices/tools.ts:192](../../frontend/components/studio/slices/tools.ts#L192).
- <a id="tools-21"></a>**TOOLS-21.** Model-gate install failures are swallowed. A failed download quietly goes back to "Install". [tool-model-gate.tsx:120](../../frontend/components/tools/tool-model-gate.tsx#L120).
- <a id="tools-22"></a>**TOOLS-22.** The gate re-checks on every visit and shows "Checking model…" each time. [tool-model-gate.tsx:66](../../frontend/components/tools/tool-model-gate.tsx#L66).
- <a id="tools-23"></a>**TOOLS-23, VIS-29.** "Copied" shows even when the clipboard write fails. [tool-result-actions.tsx:24](../../frontend/components/tools/tool-result-actions.tsx#L24).
- <a id="tools-24"></a>**TOOLS-24.** Cancel is hidden until the run call returns, and cancel errors are unhandled. [tool-run-bar.tsx:42](../../frontend/components/tools/tool-run-bar.tsx#L42).

### 6.7 Creator

- <a id="ux-16"></a>**UX-16 (M)** ✔. **Back, a mode switch or any nav throws away an unsaved Blueprint or LoRA form, with no warning.** Fix: track unsaved changes and confirm "Discard changes?". [creator-panel.tsx:131](../../frontend/components/creator/creator-panel.tsx#L131).
- <a id="shell-2"></a>**SHELL-2** ~ likely. Edit + Save rebuilds the manifest from scratch, dropping hand-edited fields (trigger words, strengths, custom size, extra models). Trigger words can't be authored in the UI at all. [use-creator-lora-form.ts:168](../../frontend/components/creator/use-creator-lora-form.ts#L168), [use-recipe-blueprint-form.ts:251](../../frontend/components/creator/use-recipe-blueprint-form.ts#L251).
- <a id="shell-24"></a>**SHELL-24.** Changing Architecture wipes the entered model URLs without asking, and the picker isn't disabled while loading. [use-recipe-blueprint-form.ts:64](../../frontend/components/creator/use-recipe-blueprint-form.ts#L64).
- <a id="shell-6"></a>**SHELL-6.** Steps, CFG and Guidance accept 0, negatives or empty, and a cleared Steps field saves 0. [recipe-defaults-section.tsx:129](../../frontend/components/creator/recipe-defaults-section.tsx#L129).
- <a id="shell-7"></a>**SHELL-7.** Save stays enabled while URLs resolve, so a double-click saves twice. [use-recipe-blueprint-form.ts:202](../../frontend/components/creator/use-recipe-blueprint-form.ts#L202).
- <a id="shell-14"></a>**SHELL-14.** SD 3.5's default URLs need a Hugging Face token, and the form gives no hint. [creator-arches.ts:481](../../frontend/lib/creator-arches.ts#L481).
- <a id="shell-25"></a>**SHELL-25.** There are two different `slugify` functions. Non-Latin names give an empty id and the error "Name is required". [recipe-form-helpers.ts:12](../../frontend/components/creator/recipe-form-helpers.ts#L12), [creator-lora-helpers.ts:11](../../frontend/components/creator/creator-lora-helpers.ts#L11).
- <a id="gapfile-6"></a>**GAPFILE-6.** In edit mode, thumbnail changes save straight to disk even if the user leaves without saving. [creator-lora-identity-section.tsx:58](../../frontend/components/creator/creator-lora-identity-section.tsx#L58), [recipe-identity-section.tsx:84](../../frontend/components/creator/recipe-identity-section.tsx#L84).
- <a id="shell-15"></a>**SHELL-15** ~ likely. A replaced thumbnail may keep showing the old image (same path, no cache-buster). [creator-thumbnail-field.tsx:56](../../frontend/components/creator/creator-thumbnail-field.tsx#L56).

### 6.8 Settings

- <a id="shell-9"></a>**SHELL-9, VIS-16 (M)** ✔. **"Change GPU…" can open with a stale vendor pre-selected** (it reads the saved vendor before settings load). Confirming the _same_ vendor still starts a multi-GB reinstall. Fix: reset the selection each time the dialog opens, and do nothing when the vendor hasn't changed. [settings-panel.tsx:89](../../frontend/components/settings/settings-panel.tsx#L89), [settings-panel.tsx:237](../../frontend/components/settings/settings-panel.tsx#L237), [gpu-vendor-dialog.tsx:63](../../frontend/components/dialogs/gpu-vendor-dialog.tsx#L63).
- <a id="shell-8"></a>**SHELL-8, UX-20, VIS-30** (UX-20 ~ likely). The ComfyUI card is a debug readout (`status:`, `healthy: yes`, the path cut off). Reinstall runs with one click and no confirm. The NVIDIA override shows as "in effect" immediately but only applies after a reinstall, which happens automatically at next launch. Settings has no general preferences. [settings-comfy-card.tsx:32](../../frontend/components/settings/settings-comfy-card.tsx#L32), [settings-gpu-card.tsx:80](../../frontend/components/settings/settings-gpu-card.tsx#L80).
- <a id="shell-22"></a>**SHELL-22.** `onGpuVendorChanged` is never wired up, and fire-and-forget calls to store actions that rethrow cause unhandled rejections. [settings/page.tsx:41](../../frontend/app/%28studio%29/settings/page.tsx#L41).

### 6.9 Wording

- <a id="install-24"></a>**INSTALL-24, UX-9, VIS-33, SHELL-23.** Engine jargon and internal notes leak into the UI:
  - "Save recipe" ("recipe" is a banned word)
  - "Official and Mine are pills. Progress lives in Downloads."
  - "Utility workflows", "USDU", "arch", "node", "Restart Comfy" (there is no such button)
  - "Force cu126", "On the lane"
  - raw architecture ids ("z-image") in LoRA cards
  - a "Resume" label on things that were never started
  - a tooltip promising a "Save as new" that doesn't exist
    [recipe-blueprint-form.tsx:118](../../frontend/components/creator/recipe-blueprint-form.tsx#L118), [blueprint-picker-dialog.tsx:150](../../frontend/components/libraries/blueprint-picker-dialog.tsx#L150), [refine-controls.tsx:96](../../frontend/components/workspace/refine-controls.tsx#L96), [recipe-identity-section.tsx:124](../../frontend/components/creator/recipe-identity-section.tsx#L124).

### 6.10 Window and shell

- <a id="shell-18"></a>**SHELL-18, VIS-6 (M)** ✔. **Nothing can be selected or copied.** Body is `select-none` and the context menu is blocked everywhere except text fields. Error messages, paths and seeds can't be copied into a bug report, and download errors are cut off with the full text only in a hover tooltip. [globals.css:301](../../frontend/app/globals.css#L301), [native-chrome.tsx:156](../../frontend/components/shell/native-chrome.tsx#L156).
- <a id="shell-20"></a>**SHELL-20, UX-25, VIS-12.** There is no minimum window size, the rails never collapse, and there are no Windows 11 Snap Layouts on the custom maximize button. At 800 px with both rails open, the stage is 160 px wide. [tauri.conf.json:14](../../backend/tauri.conf.json#L14), [side-rail.tsx:9](../../frontend/components/shell/side-rail.tsx#L9).
- <a id="shell-19"></a>**SHELL-19, VIS-31** (VIS-31 ~ likely). The custom right-click Paste skips undo (Ctrl+Z won't revert it), swallows errors and skips `onPaste` handlers. Use `execCommand('insertText')`. [native-chrome.tsx:118](../../frontend/components/shell/native-chrome.tsx#L118).
- <a id="gapclass-2"></a>**GAPCLASS-2.** There is no error boundary and no `global-error.tsx`. A render crash leaves a frameless window with no titlebar and no message (Alt+F4 and F5 still work). [app/layout.tsx:31](../../frontend/app/layout.tsx#L31).
- <a id="gapclass-8"></a>**GAPCLASS-8.** F5 and Ctrl+R reload, Ctrl+P print and Ctrl+F find all still work in release builds (WebView2 default). [native-chrome.tsx:150](../../frontend/components/shell/native-chrome.tsx#L150).
- <a id="vis-34"></a>**VIS-34.** Dialog backdrops and the startup splash cover the custom titlebar, so the window can't be moved or closed with the mouse. [ui/dialog.tsx:39](../../frontend/components/ui/dialog.tsx#L39), [startup-overlay.tsx:107](../../frontend/components/shell/startup-overlay.tsx#L107).

### 6.11 Visual design

- <a id="vis-11"></a>**VIS-11.** Acid lime is overused against DESIGN.md's rule: glow halos, four lime buttons on every hovered tile, and lime for "done" instead of green. [gallery-panel.tsx:103](../../frontend/components/workspace/gallery-panel.tsx#L103).
- <a id="vis-19"></a>**VIS-19.** Typography has drifted to 82 one-off text sizes (`text-[11px]` ×50, `text-[10px]` ×28) and four label tracking values, with no label component. [advanced-controls.tsx:138](../../frontend/components/workspace/advanced-controls.tsx#L138).
- <a id="vis-20"></a>**VIS-20.** Hard-coded white, black and zinc colors skip the theme tokens. The light theme can never be reached. The window background (#121214) differs from `--background` (#0b0b0d). [app/layout.tsx:25](../../frontend/app/layout.tsx#L25), [globals.css:182](../../frontend/app/globals.css#L182).
- <a id="vis-14"></a>**VIS-14.** Disabled buttons swallow their explanatory tooltips ("Downloading — see Downloads"). [ui/button.tsx:11](../../frontend/components/ui/button.tsx#L11).
- <a id="vis-36"></a>**VIS-36.** The Models library and token dialogs lose their close animation (empty box, remount through `key`). [models-library-dialog.tsx:376](../../frontend/components/libraries/models-library-dialog.tsx#L376).
- <a id="shell-31"></a>**SHELL-31.** The JS "md" breakpoint (800 px) doesn't match Tailwind's (768 px). Harmless today. [hooks/use-media-query.ts:10](../../frontend/hooks/use-media-query.ts#L10).

### 6.12 Accessibility

- <a id="shell-17"></a>**SHELL-17, VIS-3 (M)** ✔. **Closed side rails are hidden from screen readers but still in the tab order.** Tab walks through dozens of invisible gallery buttons and can trigger Delete on an image the user can't see. Fix: use `inert={!open}`. [side-rail.tsx:28](../../frontend/components/shell/side-rail.tsx#L28).
- <a id="install-17"></a>**INSTALL-17, VIS-4 (M)** ✔. **The onboarding and data-move overlays claim to be modal but don't trap focus or make the studio inert.** During a move, the keyboard can reach the hidden Generate button. Option cards show their selection only by color. [onboarding-overlay.tsx:805](../../frontend/components/shell/onboarding-overlay.tsx#L805), [data-dir-move-overlay.tsx:60](../../frontend/components/shell/data-dir-move-overlay.tsx#L60).
- <a id="tools-28"></a>**TOOLS-28, VIS-8 (M)** ✔. **A history row is a `role=button` div with a Delete button inside it, and its Enter/Space handler cancels the inner button**, so Delete can't be reached by keyboard. dnd-kit also reads job UUIDs aloud, and labels like "Cancel" and "+3" are unclear. [history-ui.tsx:83](../../frontend/components/jobs/history-ui.tsx#L83), [sortable-active-row.tsx:118](../../frontend/components/jobs/sortable-active-row.tsx#L118).
- <a id="vis-9"></a>**VIS-9 (M)** ✔. **Gallery tiles have no visible focus** (`outline-none`), add up to six tab stops each, and are all named "Select image". [gallery-panel.tsx:78](../../frontend/components/workspace/gallery-panel.tsx#L78).
- <a id="vis-23"></a>**VIS-23 (M)** ✔. **Several text and button pairs fail WCAG AA contrast**: muted text at 60% (about 3.4:1), and white on the destructive red (about 3.6:1). [downloads-panel.tsx:79](../../frontend/components/libraries/downloads-panel.tsx#L79), [ui/button.tsx:12](../../frontend/components/ui/button.tsx#L12).
- <a id="work-24"></a>**WORK-24.** The prompt textareas have no label and no focus ring. The progress bar is always rendered. Size presets have no `aria-pressed`. [prompt-bar.tsx:128](../../frontend/components/workspace/prompt-bar.tsx#L128).
- <a id="vis-18"></a>**VIS-18.** Selection cards and toggles (storage, GPU, Blueprint, aspect, Models-library tabs) expose no selected state. [onboarding-overlay.tsx:951](../../frontend/components/shell/onboarding-overlay.tsx#L951), [models-library-dialog.tsx:163](../../frontend/components/libraries/models-library-dialog.tsx#L163).
- <a id="vis-24"></a>**VIS-24.** Reduced motion is only partly honored: rail slides, toast shake, pulse and hover scale still run. [side-rail.tsx:30](../../frontend/components/shell/side-rail.tsx#L30).
- <a id="vis-25"></a>**VIS-25.** Size and LoRA sliders, the NVIDIA select and the search inputs have no accessible name. [prompt-bar.tsx:312](../../frontend/components/workspace/prompt-bar.tsx#L312), [lora-stack.tsx:148](../../frontend/components/libraries/lora-stack.tsx#L148).
- <a id="vis-26"></a>**VIS-26.** Shell ARIA issues: the download dot's label is ignored, and there is no `aria-current` on the media tabs and no `aria-expanded` on the rail handles. [studio-chrome.tsx:92](../../frontend/components/studio/studio-chrome.tsx#L92).
- <a id="tools-27"></a>**TOOLS-27.** Format and target chips use radio roles without radio keyboard behaviour. [tool-shell.tsx:75](../../frontend/components/tools/tool-shell.tsx#L75).
- <a id="shell-30"></a>**SHELL-30, VIS-27.** Catalog card thumbnails are unnamed duplicate buttons, there is an `<h4>` inside a button, and the header is narrower than the grid. [creator-panel.tsx:452](../../frontend/components/creator/creator-panel.tsx#L452), [blueprint-picker-dialog.tsx:276](../../frontend/components/libraries/blueprint-picker-dialog.tsx#L276).

---

## 7. Architecture & code quality

These are the design gaps behind many of the bugs above. Fixing them is what stops the same bugs coming back.

<a id="gaparch-4"></a>

#### GAPARCH-4 (medium): GPU jobs have no single owner · ✔ verified

A job's state lives in five places:

- the SQLite `jobs.status` text
- a global in-memory queue
- a `cancelled_jobs` set (pause is "cancelled _and_ paused")
- an `active_generate_jobs` set
- the frontend store

Each queued job gets its own OS thread, which wakes four times a second to check those sets. This is the shared root of [GEN-1](#gen-1), [GEN-3](#gen-3), [GEN-4](#gen-4), [GEN-5](#gen-5), [GEN-6](#gen-6), [E2E-8](#e2e-8), [GEN-11](#gen-11) and [E2E-2](#e2e-2).

**Fix:** copy the Download Manager. One GPU worker pulls the next queued row by `queue_order`. A `JobStatus` enum with allowed transitions lives in one `transition()` function. Pause, cancel, reorder and resume become DB updates plus a wake-up, and a single `current: Option<(JobId, CancelToken)>` tracks the running job. Where: [backend/src/commands/state.rs:6](../../backend/src/commands/state.rs#L6), [backend/src/comfy_queue.rs:12](../../backend/src/comfy_queue.rs#L12), [comfy_queue.rs:200](../../backend/src/comfy_queue.rs#L200), [backend/src/commands/generate.rs:56](../../backend/src/commands/generate.rs#L56).

<a id="gaparch-3"></a>

#### GAPARCH-3 (medium): there is no install ledger; "Installed" is guessed from files · ✔ verified

PLAN.md promises `installed_presets` and `model_assets` tables, but none exist. Readiness is computed four ways:

- size against a remote-size cache, with a fallback to "header looks OK" (written twice, slightly differently)
- `variant_ready` for LoRAs
- `file_ready` for upscalers
- `local_file_complete` for Prompt Tools

That is behind [DL-3](#dl-3), [BP-2](#bp-2), [RECIPE-12](#recipe-12), [DL-28](#dl-28) and the network probes in [SEC-13](#sec-13).

**Fix:** add a `model_assets` table (relative path, url, size, sha256, completed_at) that is written only after a verified, renamed-into-place download, and link Catalog rows to it. Readiness becomes a DB lookup plus a cheap file check, and uninstall becomes a reference count. Where: [backend/src/blueprints/install.rs:243](../../backend/src/blueprints/install.rs#L243), [backend/src/blueprints/list.rs:200](../../backend/src/blueprints/list.rs#L200), [docs/PLAN.md:54](../PLAN.md#L54).

<a id="gaparch-2"></a>

#### GAPARCH-2 (medium): the Catalog has no shape in code · ✔ verified

Each kind (Blueprint, LoRA, upscaler, Prompt Tools, Runtime) is wired in by hand across about 8 `match` statements in three files, plus its own event channel. Job identity crosses IPC as a text key like `lora:{id}:{arch}`, which TypeScript parses back by prefix. Special cases (`usdu`, `supir`, legacy provider aliases) hide inside those matches.

**Fix:** one Catalog row type with `key/title/plan/is_ready/uninstall/on_done`. Store the typed `DownloadSpec` on the job and send it over IPC. Where: [backend/src/download_manager/plan.rs:25](../../backend/src/download_manager/plan.rs#L25), [backend/src/download_manager/worker.rs:19](../../backend/src/download_manager/worker.rs#L19), [frontend/lib/catalog-install/job-keys.ts:1](../../frontend/lib/catalog-install/job-keys.ts#L1).

<a id="gaparch-1"></a>

#### GAPARCH-1 (medium): the Runtime install also installs every optional feature · ✔ verified

The last runtime step installs SUPIR (with a source patch and pip), Ultimate SD Upscale and QwenVL, and runs a `--upgrade` pip install into the shared Python. This makes first-run longer and more fragile, and a failure in an optional pack fails the whole runtime. Their Catalog rows then read "Installed" straight away. It is also the path behind [GAPFILE-3](#gapfile-3).

**Fix:** the runtime installs only ComfyUI. Optional packs install through their own Catalog rows. Where: [backend/src/download_manager/steps.rs:332](../../backend/src/download_manager/steps.rs#L332), [backend/src/comfy/install.rs:318](../../backend/src/comfy/install.rs#L318).

<a id="gen-18"></a>

#### GEN-18, IPC-15, E2E-32 (medium): worker spawning is copy-pasted, and job events are hand-built JSON · ✔ verified

The spawn and finish logic is copied between `commands/generate.rs`, `commands/prompt_tools.rs` and `job_spawn.rs` (the `ActiveGuard` struct is defined twice), and the copies have already drifted: generate has no crash guard, and Prompt Tools isn't tracked. `jobs://progress` is built with `json!` in about 13 places, alongside the typed `JobProgress`, which is how the double "done" event ([STORE-3](#store-3)) came about. The "is the runtime ready?" check appears six times.

**Fix:** one `JobRunner` (spawn, guard, finish) and typed events only. Where: [backend/src/commands/generate.rs:61](../../backend/src/commands/generate.rs#L61), [backend/src/job_spawn.rs:95](../../backend/src/job_spawn.rs#L95), [job_spawn.rs:237](../../backend/src/job_spawn.rs#L237), [backend/src/commands/prompt_tools.rs:45](../../backend/src/commands/prompt_tools.rs#L45).

<a id="store-17"></a>

#### STORE-17, IPC-12 (medium): event contracts are unchecked text · ✔ verified

Event names are string literals (`"jobs://progress"` appears 22 times in Rust). Payloads are often `json!` blobs, and the TypeScript side declares the shapes by hand, sometimes as duplicates of generated types (`DataDirProgress`, `DownloadProgressPayload`). Kinds and statuses are plain strings on both sides.

**Fix:** use tauri-specta typed events (`collect_events!`) and serde enums for stage, status and kind. Where: [frontend/lib/host/events.ts:22](../../frontend/lib/host/events.ts#L22), [backend/src/download_manager/worker.rs:19](../../backend/src/download_manager/worker.rs#L19), [backend/src/commands/jobs.rs:135](../../backend/src/commands/jobs.rs#L135), [frontend/components/studio/bootstrap/download-speed.ts:7](../../frontend/components/studio/bootstrap/download-speed.ts#L7).

<a id="comfy-19"></a>

#### COMFY-19 (medium): a function that looks like a "getter" can move a 2 GB folder · ✔ verified

`process_portable_root` is called from many places, and can delete and move the whole portable to `%USERPROFILE%\.ogs\cui`. That one location is shared by Dev builds, release builds and every data root. Two callers can race. The length check counts UTF-8 bytes instead of characters.

**Fix:** decide the location once, at install time. Make path resolution a pure function, and put any move behind a mutex. Where: [backend/src/comfy/paths.rs:254](../../backend/src/comfy/paths.rs#L254), [paths.rs:303](../../backend/src/comfy/paths.rs#L303).

<a id="comfy-22"></a>

#### COMFY-22 (medium): release builds log nothing · ✔ verified

The log plugin is only registered in debug builds, so every `log::warn!` and `log::error!` is dropped in production. That makes [COMFY-3](#comfy-3), [COMFY-16](#comfy-16) and every field failure impossible to diagnose.

**Fix:** a rotating Info-level file log in release, plus an "Open logs folder" action. Where: [backend/src/lib.rs:90](../../backend/src/lib.rs#L90).

**Low**

- <a id="comfy-21"></a>**COMFY-21, BP-19.** "Make sure ComfyUI is running" is copied 3–4 times, each with different status handling. Also duplicated: path validation, readiness, the two Prompt Tools commands, alias commands, and provider-id alias lists. `ProcessState.port/runtime_id` are written but never read. `copy_dir_recursive` exists four times. [comfy/process.rs:303](../../backend/src/comfy/process.rs#L303), [prompt_tools/ensure.rs:390](../../backend/src/prompt_tools/ensure.rs#L390), [download_manager/plan.rs:190](../../backend/src/download_manager/plan.rs#L190).
- <a id="recipe-7"></a>**RECIPE-7, SHELL-12.** Knowledge about each architecture is spread over about 10 `match` sites, with raw-string matches and a hand-kept TypeScript copy (`creator-arches.ts`) that has no completeness test. Use an `ArchProfile` table. [recipe/values.rs:68](../../backend/src/recipe/values.rs#L68), [creator-arches.ts:51](../../frontend/lib/creator-arches.ts#L51).
- <a id="recipe-6"></a>**RECIPE-6, WORK-22.** Default values live in 3–4 places that disagree (Qwen CFG 2.5 vs 3, SD3.5 4.5 vs 4). `default_cfg` returns an integer. USDU defaults are copied by hand into TypeScript. `DEFAULT_UPSCALE_MODEL_ID` is defined twice. [recipe/controls.rs:100](../../backend/src/recipe/controls.rs#L100), [lib/host/upscale.ts:10](../../frontend/lib/host/upscale.ts#L10), [blueprint-helpers.ts:10](../../frontend/lib/blueprint-helpers.ts#L10).
- <a id="recipe-20"></a>**RECIPE-20, UX-21.** `capabilities.upscale` and `controlnet` are declared but never read, and `batch` is read by every compiler but exposed nowhere. [blueprints/types.rs:143](../../backend/src/blueprints/types.rs#L143), [recipe/arch/checkpoint.rs:26](../../backend/src/recipe/arch/checkpoint.rs#L26).
- <a id="store-18"></a>**STORE-18, WORK-20, GAPARCH-10.** The store holds data, actions, host functions and constants. `studioRefs` mirrors store fields by hand, so `persistToRefs:false` does nothing. `lib/` imports from the store, so the layers run backwards. Comments still refer to a removed `StudioProvider`. [studio-refs.ts:8](../../frontend/components/studio/studio-refs.ts#L8), [blueprint-session/apply-detail.ts:12](../../frontend/lib/blueprint-session/apply-detail.ts#L12).
- <a id="gaparch-11"></a>**GAPARCH-11, COMFY-13, E2E-23, TOOLS-26.** Absolute paths are stored everywhere, so a data move relies on text `REPLACE` across JSON. That misses the `\\?\` runtime path (it fixes itself next launch), the `settings` table (Image-to-Prompt paths), and case and boundary issues, and isn't run in a transaction. Store paths relative to the data root. [db/path_rewrite.rs:13](../../backend/src/db/path_rewrite.rs#L13), [tools-session/persist.ts:89](../../frontend/lib/tools-session/persist.ts#L89).
- <a id="gaparch-6"></a>**GAPARCH-6.** Adding video or audio has no clean place to plug in: category is a free string compared to the tab, the gallery has no media-kind column, and generate, history and thumbnails are image-only. "Engine" is a pretend-generic string. [recipe/mod.rs:29](../../backend/src/recipe/mod.rs#L29), [tab-compute.ts:16](../../frontend/components/studio/slices/tab-compute.ts#L16).
- <a id="gaparch-7"></a>**GAPARCH-7.** Compiled graphs are never checked against the running ComfyUI's node list (only Prompt Tools checks). The app also patches third-party Python source by text search. [prompt_tools/ensure.rs:154](../../backend/src/prompt_tools/ensure.rs#L154), [upscale/nodes.rs:173](../../backend/src/upscale/nodes.rs#L173).
- <a id="gaparch-8"></a>**GAPARCH-8.** The pre–Download Manager installers are still wired in as "action" steps that the planner no longer creates. [blueprints/install.rs:15](../../backend/src/blueprints/install.rs#L15), [download_manager/steps.rs:193](../../backend/src/download_manager/steps.rs#L193).
- <a id="gaparch-9"></a>**GAPARCH-9.** Most backend logic can't be unit-tested: about 187 functions take `AppHandle`, and they rely on global statics. [comfy_queue.rs:24](../../backend/src/comfy_queue.rs#L24), [download/controls.rs:8](../../backend/src/download/controls.rs#L8).
- <a id="gaparch-13"></a>**GAPARCH-13.** Names drift: `prompt-tool` / `promptTools` / `prompt-tools`, onboarding vs first-run, `user` vs "Mine", and a `components/libraries` folder ("Libraries" is on the banned list). [commands/prompt_tools.rs:65](../../backend/src/commands/prompt_tools.rs#L65), [lib/host/types.ts:90](../../frontend/lib/host/types.ts#L90).
- <a id="ipc-6"></a>**IPC-6, BP-20, STORE-22.** About 20 commands are dead or duplicated (`*_official_*` aliases, old `install_*`, `free_comfy_vram`, `is_data_dir_moving`). `cancel_blueprint_install` cancels _whatever_ download is active. [commands/mod.rs:27](../../backend/src/commands/mod.rs#L27), [commands/blueprints.rs:143](../../backend/src/commands/blueprints.rs#L143), [lib/host/blueprints.ts:16](../../frontend/lib/host/blueprints.ts#L16).
- <a id="ipc-24"></a>**IPC-24.** The data-move overlay can't resync after a webview reload, because `is_data_dir_moving` is never called. [data-dir-move-overlay.tsx:29](../../frontend/components/shell/data-dir-move-overlay.tsx#L29).
- <a id="ipc-19"></a>**IPC-19.** The generate payload and gallery metadata are untyped JSON with hand-written TypeScript shapes, and USDU step defaults disagree between Rust and TypeScript. [commands/generate.rs:17](../../backend/src/commands/generate.rs#L17), [lib/host/upscale.ts:9](../../frontend/lib/host/upscale.ts#L9).
- <a id="ipc-23"></a>**IPC-23, STORE-23.** Small contract leftovers: an event with no listener (`prompt-tools://updated`), wrong docs, LoRA and upscale catalogs refetched twice per install, a "LoRA ready" toast showing raw ids, and a placeholder runtime row with a random id. [prompt_tools/ensure.rs:143](../../backend/src/prompt_tools/ensure.rs#L143), [host-listeners-models.ts:20](../../frontend/components/studio/bootstrap/host-listeners-models.ts#L20).
- <a id="store-15"></a>**STORE-15, IPC-20, UX-26.** Floating promises with no `.catch` (GPU detect, ComfyUI status, download Pause/Resume, gallery delete rethrow). If GPU detection fails, the vendor-choice gate is skipped. [startup-hydrate.ts:250](../../frontend/components/studio/bootstrap/startup-hydrate.ts#L250), [tool-model-gate.tsx:322](../../frontend/components/tools/tool-model-gate.tsx#L322).
- <a id="gen-14"></a>**GEN-14, IPC-22.** Deleting one image of a batch tries to delete the whole job's history row. It only fails because a foreign-key error is swallowed. [commands/gallery.rs:170](../../backend/src/commands/gallery.rs#L170).
- <a id="install-16"></a>**INSTALL-16.** `onboarding-overlay.tsx` is a 1,246-line component with about 22 `useState`s, about 10 effects and three nested ternary step chains. Split it into step components plus a state machine. [onboarding-overlay.tsx:86](../../frontend/components/shell/onboarding-overlay.tsx#L86).
- <a id="install-25"></a>**INSTALL-25.** Dead, duplicated and misleading first-run code: a re-export barrel, `hfSkipped` that is never read, history-order assumptions, and identical branches. [lib/onboarding.ts:1](../../frontend/lib/onboarding.ts#L1).
- <a id="tools-10"></a>**TOOLS-10.** History parsing is done twice (TypeScript and Rust), and so is architecture-to-target mapping. [history-parse.ts:23](../../frontend/components/jobs/history-parse.ts#L23), [comfy_queue.rs:99](../../backend/src/comfy_queue.rs#L99).
- <a id="tools-25"></a>**TOOLS-25.** The two tool flows are copy-pasted in the slice and the panels. [slices/tools.ts:202](../../frontend/components/studio/slices/tools.ts#L202).
- <a id="tools-19"></a>**TOOLS-19.** The enhancer's saved `seeded` flag makes its handoff paths dead after the first visit. [prompt-enhancer-panel.tsx:50](../../frontend/components/tools/prompt-enhancer-panel.tsx#L50).
- <a id="tools-31"></a>**TOOLS-31.** Extra barrel files, and the queue rail subscribes to the whole `controlValues` object. [job-queue-rail.tsx:41](../../frontend/components/jobs/job-queue-rail.tsx#L41).
- <a id="dl-30"></a>**DL-30.** HTTP plumbing is duplicated across three clients, with two provider enums, a dead 6-hour wait loop and `#[allow(unused_imports)]` re-exports. [download/http.rs:4](../../backend/src/download/http.rs#L4), [download_manager/api.rs:152](../../backend/src/download_manager/api.rs#L152).
- <a id="vis-21"></a>**VIS-21.** The catalog card is copy-pasted five times, the progress view twice, and the GPU vendor list twice. [blueprint-picker-dialog.tsx:236](../../frontend/components/libraries/blueprint-picker-dialog.tsx#L236), [onboarding-install-progress.tsx:180](../../frontend/components/shell/onboarding-install-progress.tsx#L180).
- <a id="bp-28"></a>**BP-28.** Seeded settings rows are never used, and `set_setting` accepts any key and stores untrimmed values. [db/migrate.rs:39](../../backend/src/db/migrate.rs#L39).
- <a id="recipe-21"></a>**RECIPE-21.** LoRA pack data: trigger words are per pack but apply to only one variant, strength isn't clamped, and parse errors are swallowed. [content/loras/cinematic-shot/manifest.json](../../content/loras/cinematic-shot/manifest.json), [recipe/lora.rs:15](../../backend/src/recipe/lora.rs#L15).
- <a id="recipe-22"></a>**RECIPE-22.** Dead branches and duplicate logic in the upscale tail. Z-Image ignores `weightDtype`. [recipe/upscale_tail.rs:78](../../backend/src/recipe/upscale_tail.rs#L78).
- <a id="work-15"></a>**WORK-15.** `handleCancel` is unused, `activeJobId` drives no UI, and an unused `category` prop is passed around. [slices/generation.ts:173](../../frontend/components/studio/slices/generation.ts#L173).

**Docs**

- <a id="comfy-29"></a>**COMFY-29, GAPARCH-12, BUILD-19.** The docs describe things that don't exist: a plugin interface, a plugin loader, `model_assets` tables, "resume+checksum", a "managed port", `gpu.rs`, `PLAN-RECIPE-BLUEPRINTS.md`. Links point to a non-existent root `lib/`. The README's "pure helpers" and "Quick TS + ESLint" descriptions are wrong, and the coverage badge has no threshold behind it. Split PLAN.md into "current" and "future". [docs/PLAN.md:225](../PLAN.md#L225), [docs/gpu-support-plan.md:13](../gpu-support-plan.md#L13), [docs/contributing/adding-model-architectures.md:7](../contributing/adding-model-architectures.md#L7), [README.md:10](../../README.md#L10).
- <a id="vis-10"></a>**VIS-10.** DESIGN.md no longer matches the UI: a floating pill header vs the real full-width titlebar, "the pill is special", label stamps, and a theme toggle that doesn't exist. Decide which is right. [DESIGN.md:1](../../DESIGN.md#L1), [titlebar.tsx:207](../../frontend/components/shell/titlebar.tsx#L207).
- <a id="gen-24"></a>**GEN-24.** IPC doc comments give the wrong values (`waiting` vs `queued`, `prompt-tools` vs `prompt-tool`), and `preview_dir` and `previews_dir` mean different folders. [ipc.rs:113](../../backend/src/ipc.rs#L113).

---

## 8. Performance

<a id="ipc-1"></a>

#### COMFY-4, DL-10, GEN-12, BP-1, IPC-1, E2E-7, SEC-21, SHELL-3 (high): slow work runs on the window's main thread · ✔ verified

- **Where:** [backend/src/commands/runtime.rs:86](../../backend/src/commands/runtime.rs#L86), [backend/src/comfy/process.rs:19](../../backend/src/comfy/process.rs#L19), [backend/src/commands/util.rs:26](../../backend/src/commands/util.rs#L26), [backend/src/commands/downloads.rs:8](../../backend/src/commands/downloads.rs#L8), [backend/src/commands/generate.rs:108](../../backend/src/commands/generate.rs#L108), [backend/src/commands/gallery.rs:212](../../backend/src/commands/gallery.rs#L212), [backend/src/blueprints/crud.rs:38](../../backend/src/blueprints/crud.rs#L38), [backend/src/providers/huggingface.rs:70](../../backend/src/providers/huggingface.rs#L70), [backend/src/commands/blueprints.rs:67](../../backend/src/commands/blueprints.rs#L67)
- **What happens:** Only 4 of 86 commands are `async`. In Tauri 2 the rest run on the main thread, and several of them block:
  - `start_comfyui` (called automatically at every launch) runs the VC++ check, a possible pip install, and an `import torch` probe before it returns, even though its doc says "returns immediately"
  - CivitAI resolve and expand calls have 45 s timeouts
  - Hugging Face "gated" HEAD probes in `get_detail` have 30 s timeouts
  - GPU detection (nvidia-smi and PowerShell WMI) runs with no caching
  - `/interrupt` on Cancel has a 10 s timeout
  - Copy-to-clipboard decodes a full 4K image
  - a 6-hour `wait` loop is reachable
- **Why it matters:** The window shows "Not Responding" for seconds on every launch, and for much longer on slow networks. Users think it crashed and kill it mid-install. The code knows: "Blocking probes during enqueue freeze the UI".
- **Fix:** Mark every command that does I/O `#[tauri::command(async)]` and use `spawn_blocking`. Move start-up preflight into the existing background health thread. Take the gated flag from cache, never from inline probes. Cache GPU detection.

<a id="store-8"></a>

#### STORE-8, WORK-2, UX-17 (medium): the gallery re-parses every item on every update and re-renders every tile per preview frame · ✔ verified

- **Where:** [frontend/components/studio/selectors/select-catalog.ts:22](../../frontend/components/studio/selectors/select-catalog.ts#L22), [frontend/lib/host/gallery.ts:6](../../frontend/lib/host/gallery.ts#L6), [frontend/components/studio/media-workspace.tsx:191](../../frontend/components/studio/media-workspace.tsx#L191), [frontend/components/workspace/gallery-panel.tsx:273](../../frontend/components/workspace/gallery-panel.tsx#L273), [backend/src/db/gallery.rs:6](../../backend/src/db/gallery.rs#L6)
- **What happens:** Four selectors `JSON.parse` every gallery item's metadata on every store change: keystrokes, download ticks, step events. An inline callback breaks tile memoisation, so each preview frame re-renders every tile, each with up to five tooltip roots. There is no virtualisation, and `list_gallery` returns the whole table.
- **Why it matters:** Typing lag and stutter during generation once the gallery has thousands of images.
- **Fix:** Parse once at ingest (or have the backend send typed columns). Memoise per tab. Pass stable callbacks. Virtualise the grid and page the query.

<a id="install-18"></a>

#### INSTALL-18 (medium): GPU detection runs three times on every launch · ✔ verified

Each run starts PowerShell and nvidia-smi, even for users who finished setup. [onboarding-overlay.tsx:149](../../frontend/components/shell/onboarding-overlay.tsx#L149), [startup-hydrate.ts:255](../../frontend/components/studio/bootstrap/startup-hydrate.ts#L255), [commands/util.rs:33](../../backend/src/commands/util.rs#L33). **Fix:** detect once, cache it in state, and skip the onboarding bootstrap when it isn't needed.

**Low**

- <a id="sec-13"></a>**SEC-13.** Every catalog listing sends anonymous HEAD probes for every model URL (the "gated" cache isn't saved). That is also a privacy point for an app sold as "local and private". The User-Agent says version `0.1`. [commands/blueprints.rs:19](../../backend/src/commands/blueprints.rs#L19), [blueprints/list.rs:186](../../backend/src/blueprints/list.rs#L186).
- <a id="dl-13"></a>**DL-13.** Size probes repeat for steps whose probe keeps failing. Every token sync clears the resolve cache, so each CivitAI file is resolved about 3 times. [download_manager/worker.rs:142](../../backend/src/download_manager/worker.rs#L142), [providers/mod.rs:128](../../backend/src/providers/mod.rs#L128).
- <a id="dl-14"></a>**DL-14.** A full snapshot (50 history jobs, with an extra query per job) is rebuilt every 800 ms while downloading. [download_manager/steps.rs:131](../../backend/src/download_manager/steps.rs#L131).
- <a id="store-9"></a>**STORE-9.** `StudioChrome` subscribes to the whole download snapshot and re-renders the titlebar and dialogs on every tick. [studio-chrome.tsx:24](../../frontend/components/studio/studio-chrome.tsx#L24).
- <a id="store-21"></a>**STORE-21, TOOLS-13, SHELL-16, IPC-21.** Images cross IPC as JSON number arrays (a 10 MB image becomes about 40 MB of JSON), with no size cap on thumbnails. A `.jfif` file fails. Use raw binary IPC or pass a file path. [lib/host/prompt-tools.ts:17](../../frontend/lib/host/prompt-tools.ts#L17), [creator-thumbnail-field.tsx:11](../../frontend/components/creator/creator-thumbnail-field.tsx#L11).
- <a id="gen-20"></a>**GEN-20.** A new reqwest blocking client (with its own runtime thread) is built for every `/history` poll. [generate/wait.rs:101](../../backend/src/generate/wait.rs#L101).
- <a id="gen-21"></a>**GEN-21** ~ likely. Every preview frame is written with no throttle and no atomic write, and non-image binary messages become `.bin` previews. [generate/wait.rs:70](../../backend/src/generate/wait.rs#L70).
- <a id="work-19"></a>**WORK-19.** The size slider writes the whole session to SQLite on every tick. [slices/generation.ts:78](../../frontend/components/studio/slices/generation.ts#L78).
- <a id="tools-11"></a>**TOOLS-11.** History loads the whole jobs table and every gallery row on each `jobs://history` event. [job-queue-expand-dialog.tsx:77](../../frontend/components/jobs/job-queue-expand-dialog.tsx#L77), [db/jobs.rs:59](../../backend/src/db/jobs.rs#L59).
- <a id="comfy-20"></a>**COMFY-20, E2E-25.** Start-up preflight (VC++, Manager pip, torch probe) runs _before_ the "already running?" check and outside the lock, so overlapping starts duplicate it. [comfy/process.rs:19](../../backend/src/comfy/process.rs#L19).
- <a id="gapclass-4"></a>**GAPCLASS-4.** Every 2 GB ComfyUI archive is kept forever, one per version and per GPU vendor. This PC already has both AMD and NVIDIA archives (3.85 GB). There is no Storage view to reclaim the space. [comfy/install.rs:109](../../backend/src/comfy/install.rs#L109).
- <a id="build-9"></a>**BUILD-9.** The coding standards say "rely on the React Compiler", but it isn't enabled. [next.config.ts:3](../../frontend/next.config.ts#L3), [docs/contributing/coding-standards.md:65](../contributing/coding-standards.md#L65).

---

## 9. Tests, build & release

**Actual check results** (run during the audit on this branch):

| Check                                              | Result                                                                                                    |
| -------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `bun run typecheck`                                | ✅ passes. Test files are excluded, though, and they hold 169 type errors (BUILD-5).                      |
| `bunx eslint frontend`                             | ✅ passes, no warnings (test files are ignored)                                                           |
| `bun run test` (Vitest)                            | ✅ 128 files, 396 tests, all pass (about 72 s)                                                            |
| `bun run test:coverage`                            | ✅ lines 100% (4650/4650), statements 99.58%, branches 96.42%                                             |
| `bun run build` (Next static export)               | ✅ passes                                                                                                 |
| `cargo clippy --all-targets` / `bun run lint:rust` | ✅ passes with **10 warnings**                                                                            |
| `bun run test:rust`                                | ⚠️ **exits 0 but runs nothing on Windows**, and filters to `recipe::` elsewhere                           |
| `cargo test --lib` (direct)                        | ❌ **crashes: `STATUS_ENTRYPOINT_NOT_FOUND` (0xc0000139)**                                                |
| `bun run ipc:check`                                | ❌ **exits 1.** 1,238-line diff, almost all formatting, plus about 35 missing doc comments; no type drift |

So the green results check less than they seem to: no CI, no Rust tests on the only supported OS, and a contract check that can never pass.

<a id="build-2"></a>

#### BUILD-2 (high): Rust tests can't run on Windows, and `test:rust` reports success anyway · ✔ verified

The Tauri build embeds the Windows manifest into binaries only (`rustc-link-arg-bins`), so the test binary crashes on start. `scripts/test-rust.mjs` skips Windows with exit 0. Elsewhere it only runs `recipe::`, so about 55 other tests (paths, GPU, pins, uninstall, path rewrite) never run anywhere. **Fix:** embed the manifest for test targets too (or move pure code to a crate with no Tauri dependency), then drop the skip and the filter. Where: [scripts/test-rust.mjs:10](../../scripts/test-rust.mjs#L10), [backend/build.rs:4](../../backend/build.rs#L4).

- <a id="build-1"></a>**BUILD-1 (M)** ✔. There is no CI, no Dependabot, nothing. Three versions shipped with only a pre-commit hook (lint, typecheck, lint-staged: no tests, no clippy, no IPC check). Add a windows-latest workflow. [docs/contributing/README.md:20](../contributing/README.md#L20), [.husky/pre-commit:1](../../.husky/pre-commit#L1).
- <a id="ipc-13"></a>**IPC-13, BUILD-3 (M)** ✔. `ipc:check` can never pass. lint-staged reformats the generated bindings with Prettier, while the generator writes raw output. The bindings were also edited by hand (commit 35dc120). Put `frontend/lib/generated/` in `.prettierignore` (or format in `ipc:types`), regenerate, and run it in CI. [package.json:25](../../package.json#L25), [.prettierignore:1](../../.prettierignore#L1), [frontend/lib/generated/bindings.ts:337](../../frontend/lib/generated/bindings.ts#L337).
- <a id="build-5"></a>**BUILD-5 (M)** ✔. Tests are left out of typecheck and lint, and hide 169 type errors from out-of-date data (`activeDetail`, `toolsPath`, a host mock of removed functions). [frontend/tsconfig.typecheck.json:3](../../frontend/tsconfig.typecheck.json#L3), [frontend/test/mocks/host.ts:4](../../frontend/test/mocks/host.ts#L4).
- <a id="recipe-8"></a>**RECIPE-8, BUILD-7 (M)** ✔. Nothing compiles the 17 shipped Blueprints, nothing checks that graph links point at real nodes, LoRA is tested only on Krea 2, there are no error-path tests, and the USDU tests lock in the bug. Add a test that walks every `content/blueprints/*/manifest.json`. [recipe/tests.rs:6](../../backend/src/recipe/tests.rs#L6).
- <a id="comfy-28"></a>**COMFY-28 (M)** ✔. Lifecycle, relocation and data-move failure paths have no tests. The path-rewrite test uses a plain path, while production paths are `\\?\`. [db/path_rewrite.rs:133](../../backend/src/db/path_rewrite.rs#L133).
- <a id="dl-31"></a>**DL-31 (M)** ✔. Nothing tests the download state machine, resume/416 handling, provider parsing, token stripping or architecture mapping. [download_manager/worker.rs](../../backend/src/download_manager/worker.rs).
- <a id="gen-25"></a>**GEN-25, E2E-31 (M)** ✔. `comfy_queue`, `job_spawn`, the data-move flow, the download worker and `transfer` have zero tests. [comfy_queue.rs](../../backend/src/comfy_queue.rs), [job_spawn.rs](../../backend/src/job_spawn.rs).
- <a id="install-27"></a>**INSTALL-27 (M)** ✔. Onboarding tests mock behaviour the real store can't produce (a rejected `requestBlueprintInstall`), and miss re-gating and in-session state. [onboarding-overlay.test.tsx:1100](../../frontend/components/shell/onboarding-overlay.test.tsx#L1100).
- <a id="build-6"></a>**BUILD-6, SHELL-29, STORE-20, WORK-23, TOOLS-29** (SHELL-29, TOOLS-29 ~ likely). Many tests chase coverage rather than behaviour: `coverage-gaps.test.tsx` uses fake Selects that assert the scheduler got "euler", 22 tests are named "covers…", wrappers are tested against mocked bindings, fixtures hide WORK-1, and nothing tests the startup races. [coverage-gaps.test.tsx:16](../../frontend/components/coverage-gaps.test.tsx#L16), [session-persist.test.ts:214](../../frontend/components/studio/slices/session-persist.test.ts#L214).
- <a id="bp-25"></a>**BP-25, SEC-24.** There are no tests for the security-critical helpers: path validators with `\x`, `C:x` and `a:b`, host detection, the URL opener, token redaction, and migrations. [blueprints/install.rs:271](../../backend/src/blueprints/install.rs#L271).
- <a id="vis-37"></a>**VIS-37.** No accessibility tests and no jsx-a11y rules. [eslint.config.mjs:1](../../eslint.config.mjs#L1).
- <a id="gen-26"></a>**GEN-26, BUILD-13.** A `#[test]` rewrites the committed bindings on any plain `cargo test`. [ipc.rs:240](../../backend/src/ipc.rs#L240).
- <a id="build-4"></a>**BUILD-4.** The production build script never puts `.env.local` back, because `process.exit` skips `finally`. [scripts/build-frontend.mjs:24](../../scripts/build-frontend.mjs#L24).
- <a id="build-10"></a>**BUILD-10** ~ likely. The MSIX pack may ship stale catalogs from `target/release`. [packaging/msix/pack.ps1:169](../../packaging/msix/pack.ps1#L169).
- <a id="build-11"></a>**BUILD-11** ~ likely. Committed VC++ DLLs (embedded with `include_bytes!`) come from System32, with no third-party notice and no hashes. [backend/resources/vc140/README.md:9](../../backend/resources/vc140/README.md#L9).
- <a id="build-14"></a>**BUILD-14.** A release means editing six files by hand. The MSIX template still says 0.2.0.0. A pre-release version breaks the MSIX version. `identity.json` can override the version. The `write-release-notes` skill referenced in the docs doesn't exist. [packaging/msix/pack.ps1:61](../../packaging/msix/pack.ps1#L61).
- <a id="build-15"></a>**BUILD-15.** `rust-version = "1.77.2"`, but the dependencies need 1.93. `authors = ["you"]`, and the binary is called `app.exe`. [backend/Cargo.toml:9](../../backend/Cargo.toml#L9).
- <a id="build-16"></a>**BUILD-16, VIS-22.** Hygiene: a broken `start` script, `graphify` in `cleanup`, unused `tw-animate-css` and `react-day-picker`, about 30 unused UI components, a stale `generated/ipc.ts`, and two reqwest versions. [package.json:9](../../package.json#L9).
- <a id="build-17"></a>**BUILD-17.** Pre-commit runs `eslint --fix` on the whole tree, and its fixes don't go into the commit. [.husky/pre-commit:1](../../.husky/pre-commit#L1).
- <a id="build-18"></a>**BUILD-18.** Clippy warnings aren't gated (10 so far, including 13-argument functions). [package.json:17](../../package.json#L17).
- <a id="bp-27"></a>**BP-27.** Cargo leftovers: two reqwest major versions, mobile crate types, template metadata, and the ComfyUI version string written five times. [backend/Cargo.toml:14](../../backend/Cargo.toml#L14), [backend/src/pins.rs:10](../../backend/src/pins.rs#L10).

---

<a id="missing"></a>

## 10. Missing features

| Priority | Feature                                                      | Why it matters for this user                                                      | Effort                 | IDs                           |
| -------- | ------------------------------------------------------------ | --------------------------------------------------------------------------------- | ---------------------- | ----------------------------- |
| 1        | **Batch count / variations grid**                            | Exploring is the core loop. The backend already reads `batch`                     | S                      | UX-29                         |
| 2        | **Upscale or refine an existing gallery image**              | "I like this one, make it big" currently means regenerating it                    | S–M                    | UX-28, E2E-19                 |
| 3        | **Image info panel, plus lightbox prev/next and actions**    | "What made this?" is hidden in History. The lightbox is a dead end                | S–M                    | WORK-18, UX-13                |
| 4        | **Img2img / Vary, then inpaint and outpaint**                | Iterating on a good image is what users do next; every competitor has it          | M–L                    | UX-27                         |
| 5        | **Gallery search, favorites, filters, multi-select**         | Past a few hundred images nothing can be found                                    | M                      | UX-30, WORK-18                |
| 6        | **Auto-updater and a signed NSIS installer**                 | Fixes never reach direct-download users. SmartScreen warns on install             | S–M                    | UX-34, BUILD-8 (~ likely)     |
| 7        | **Low-VRAM mode, choose a GPU, "job done" notifications**    | 6–8 GB users hit out-of-memory errors with no fix. Long installs need babysitting | S each                 | UX-35                         |
| 8        | **Retry failed jobs from History**                           | After an out-of-memory crash the prompt is lost                                   | S                      | TOOLS-9                       |
| 9        | **Prompt history, saved prompts, style chips, wildcards**    | Losing good prompts; one-click styles are Fooocus's biggest win                   | S–M                    | UX-32                         |
| 10       | **Export / Save As / drag-out, A1111-style metadata**        | Getting images out needs "Reveal in folder"; Civitai loses the settings           | S–M                    | UX-31, VIS-32                 |
| 11       | **Storage view, cleanup, full uninstall**                    | Tens of GB left behind or orphaned with no way to see or free them                | S–M                    | GAPCLASS-5, BP-17, GAPCLASS-4 |
| 12       | **LoRA compatibility across SDXL / Pony / Illustrious**      | LoRAs are silently skipped on related models                                      | S                      | RECIPE-10                     |
| 13       | **ControlNet / reference image**                             | Composition control keeps power users on ComfyUI                                  | M–L                    | UX-33                         |
| 14       | **macOS / Linux, or at least a clear "Windows only" screen** | Non-Windows users fail late with a raw error                                      | S (message) / L (port) | UX-36                         |

Notes:

- <a id="ux-27"></a>**UX-27.** Only `txt2img` is allowed (`recipe/mod.rs:34`), and every compiler hard-codes `denoise: 1.0`. A new `flowType` fits the Blueprint compiler cleanly.
- <a id="ux-28"></a>**UX-28, E2E-19.** Refine only exists as an extra step on a _new_ generation. Add an upscale-only job (LoadImage → upscale tail).
- <a id="ux-29"></a>**UX-29.** On the roadmap already (PLAN.md "Batch gen"). The simplest version is N queued jobs with increasing seeds.
- <a id="work-18"></a>**WORK-18.** Table-stakes gaps: batch, prompt history, favorites/search, metadata view, copy prompt/seed, compare, img2img, sampler choice, drag-out. `comfy-samplers.ts` exists but only Creator uses it.
- <a id="ux-30"></a>**UX-30.** `commands/gallery.rs` only has list/add/delete/reveal/copy, but PLAN.md promises a "Lightroom-style library".
- <a id="ux-31"></a>**UX-31, VIS-32.** `draggable={false}` everywhere, and a global `dragstart` block. Drag-out needs a native Tauri drag plugin.
- <a id="ux-32"></a>**UX-32.** History keeps past prompts, but there are no saved prompts, styles or wildcards.
- <a id="ux-33"></a>**UX-33.** `capabilities.controlnet` is always false and has no code path. README lists it as "Next".
- <a id="ux-34"></a>**UX-34, BUILD-8.** No updater plugin and no signing block. The Store MSIX updates itself; NSIS users don't.
- <a id="ux-35"></a>**UX-35.** ComfyUI launch arguments are fixed. There is no `--lowvram`, no `--cuda-device`, and no notification plugin.
- <a id="ux-36"></a>**UX-36.** `install.rs:75` returns "Windows-only for now" deep in the flow.
- <a id="tools-9"></a>**TOOLS-9.** Failed or cancelled generate jobs show "No prompt stored", though `paramsJson` holds it; Rust already parses it for the queue.
- <a id="recipe-10"></a>**RECIPE-10.** LoRA variants match on an exact architecture string, and the payload silently drops other ones.
- <a id="bp-17"></a>**BP-17.** Editing a Blueprint's models, or dropping an Official one in an update, leaves weights that can never be reclaimed.
- <a id="gapclass-5"></a>**GAPCLASS-5 (M)** ✔. The installer's "delete app data" removes `studio.opengen` folders, but the data lives in `Open Gen Studio`, a custom folder or `%USERPROFILE%\.ogs`, so uninstalling leaves 50–200 GB behind. Add an NSIS uninstall hook and a "Remove all app data" action in Settings.

---

## 11. Suggested roadmap

**Now (this week or two: stop the bleeding)**

1. Fix the torch upgrade ([GAPFILE-3](#gapfile-3)), then check every existing dev and test runtime.
2. Add the single-instance plugin ([GAPFILE-1](#gapfile-1)) and a release log file ([COMFY-22](#comfy-22)).
3. Make the data-folder move copy-then-switch, with a proper worker drain ([COMFY-1](#comfy-1), [E2E-2](#e2e-2), [GEN-5](#gen-5)).
4. Separate "install broken" from "start failed", and show the wizard only until first-run is done ([COMFY-6](#comfy-6), [INSTALL-2](#install-2), [INSTALL-3](#install-3)).
5. Stop the snapshot auto-restart ([IPC-2](#ipc-2)) and the launch-time session wipe ([STORE-1](#store-1)).
6. Download to `.part` and rename ([DL-3](#dl-3), [DL-6](#dl-6)). Redact the CivitAI key ([DL-1](#dl-1)). Do an exact host match for the HF token ([DL-2](#dl-2)).
7. Make gallery delete undoable ([WORK-3](#work-3)). Fix USDU sigmas ([RECIPE-1](#recipe-1)) and Structured/JSON parsing ([TOOLS-1](#tools-1)).
8. Make the start, status, detect and resolve commands async ([IPC-1](#ipc-1)). Show a startup error dialog ([COMFY-3](#comfy-3)).
9. Get Rust tests running on Windows, add a minimal CI, and fix `ipc:check` ([BUILD-2](#build-2), [BUILD-1](#build-1), [IPC-13](#ipc-13)).

**Next (the structural fixes that remove whole bug families)**

1. One GPU job worker with a `JobStatus` enum, modelled on the Download Manager ([GAPARCH-4](#gaparch-4), [GEN-18](#gen-18)).
2. An install ledger (`model_assets`) plus checksums ([GAPARCH-3](#gaparch-3), [DL-26](#dl-26)).
3. Typed events and enums for stage, status and kind ([STORE-17](#store-17)). Per-job cancel tokens ([DL-8](#dl-8)).
4. One safe-path helper. Remove dead and dangerous IPC commands. Add a CSP ([SEC-3](#sec-3), [SEC-4](#sec-4), [SEC-10](#sec-10), [BP-26](#bp-26), [BP-6](#bp-6)).
5. A port per launch with an identity check. A Job Object for ComfyUI. A crash watcher ([COMFY-5](#comfy-5), [COMFY-8](#comfy-8), [COMFY-16](#comfy-16)).
6. Make Runtime install only ComfyUI ([GAPARCH-1](#gaparch-1)). Reinstall that keeps custom nodes and the old runtime until the new one works ([GAPFILE-2](#gapfile-2), [GAPCLASS-3](#gapclass-3)).
7. Studio quality: pack size defaults, preflight checks, error translation, shortcuts, accessibility basics (inert rails, focus, labels) ([WORK-1](#work-1), [WORK-9](#work-9), [GEN-10](#gen-10), [WORK-17](#work-17), [SHELL-17](#shell-17)).
8. Gallery performance (parse once, virtualise, paging) ([STORE-8](#store-8)).

**Later (grow the product)**

1. Batch, upscale-existing, the info panel, gallery search and favorites, export and drag-out.
2. Img2img / Vary, then inpaint, then ControlNet / reference image.
3. Updater and signing, a Storage view, a full uninstall, low-VRAM mode.
4. An `ArchProfile` table driving both Rust and the Creator. A `MediaKind` enum before any video or audio Blueprint.
5. Update DESIGN.md and PLAN.md to match reality, then do a visual consistency pass (labels, colors, lime usage).

---

## 12. Appendix: what was checked and how

**Method.**

- **16 area reviewers** each read one part of the app in depth: runtime, downloads, generate, recipe compiler, Blueprints/Creator backend, store, workspace, install flow, tools, shell, security, IPC, UX, visual, build, end-to-end journeys.
- **3 "gap critics"** then looked for what the first round missed: by file (every source file nobody had cited), by type of problem (multiple instances, crash recovery, upgrades, disk use, uninstall, Windows storage, hanging processes), and by architecture.
- **Every finding was checked again by an independent verifier** against the code. High-severity findings got a second check from a "skeptic". Many severities were lowered as a result. Each entry's tag shows where it ended up.
- **Build checks were actually run** (table in section 9). The critical torch finding was confirmed on this PC (`torch 2.15.0+cpu` in the Dev runtime).

**Counts.**

- Findings submitted and kept: **477** (refuted and removed: **4**).
- By status: **about 425 confirmed**, **about 52 likely** (plausible), **0 disputed**, **0 unverified**.
- After merging duplicates, the report has **307 items**: **1 critical**, **16 high**, **97 medium** and **179 low**, plus **14 feature requests** that carry no severity (section 10).
- By report section: bugs 109, UX and UI 85 (12 of them accessibility), architecture and code quality 40 (including 3 docs items), tests/build/release 22, security and privacy 21, performance 15, missing features 15.

**Claims checked and thrown out** (looked at, found not to hold):

- **GEN-22**, "/view query parameters only half URL-encoded". Blueprint ids and filename prefixes can only contain `[A-Za-z0-9_-]`, so the bad characters can't occur.
- **WORK-25**, "negative prompt disappears at CFG ≤ 1; cfg_scale ignored". Hiding the negative at CFG ≤ 1 is intended and matches sampler behaviour, and `cfg_scale` is never produced.
- **VIS-35**, "toasts overlap the queue rail controls". They overlap by about 2 px; the buttons stay clickable.
- **GAPFILE-5**, "LoRA stack shows incompatible packs as Needs download". The selector already filters them out before the stack renders.

The full finding data (id, area, title, category, severity, status) is in `audit-findings.json` in the session scratchpad.
