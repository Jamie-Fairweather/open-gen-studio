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
|  Chat · Image · Tools · Creator · Downloads …  |
+----------------------|-------------------------+
                       |  Tauri IPC + events
                       |  (queries, commands, progress)
+------------------------------------------------+
|               Rust / Tauri host                |
|  SQLite (local store) · install ledger         |
|  GPU job queue · Download Manager              |
|  GPU detect · ComfyUI supervisor               |
|  Recipe compiler · safety checks · updater     |
|  Chat turn driver                              |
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
- **chat_threads** / **chat_messages** / **chat_turn_jobs** / **chat_message_assets**: Chat mode's threads (`db/chat.rs`). Messages form a tree through `parent_id`, so editing or retrying one adds a branch; the thread's `head_message_id` is the branch on screen. Each message lists the Jobs its turn queued and the pictures it shows. Links to `jobs` and `gallery_items` are cleared, never blocking, when those rows are deleted, and deleting a thread keeps its gallery pictures. A thread's files live in `{library}/chat/<thread>/` (`chat/store.rs`): copies of its inputs and masks in `inputs/` ([ADR 0003](../adr/0003-chat-input-storage.md)), never under `gallery/` or `prompt-tools/`. Deleting the thread deletes the folder. More in [The V18 tables](#the-v18-tables).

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

**Chat mode** is on for everyone: `chatEnabled()` (`frontend/lib/chat/flag.ts`) is true in every build, so the **Studio | Chat** toggle sits after the app name in the titlebar (`frontend/components/studio/mode-toggle.tsx`). Setting `CHAT_ENABLED` back to `false` hides Chat again; a dev build with it off can still turn Chat on with `localStorage.setItem('ogs.chat','1')` in devtools and a reload. Studio mode is the nav the app always had; Chat mode shows a Chat nav item (back to `/chat` and its last thread), then Downloads and Settings. The mode follows the route (`followRoute` in the UI slice, `modeOfTab` in `frontend/lib/app-mode.ts`): `/chat` is Chat, the Image, Tools and Creator pages are Studio, and Downloads and Settings keep the mode you came from. Switching to Studio goes back to the last Studio page used. Setup asks "How do you want to start?" right after the Hardware check; starting in Chat makes the chat model step required, starting in Studio skips it. Where launch opens is `launchMode` (`frontend/lib/app-mode.ts`, read by `startup-hydrate.ts`): Settings → Start in (`start_in`) forces Studio or Chat, and its default, Where I left off, opens the mode the app was last in (`ui_last_mode`, saved by `followRoute` whenever the mode changes, by setup with the mode it lands in, and by launch when Start in forces the other mode), on Studio's last Tools page or Chat's last thread. Setup never writes `start_in`. No `ui_last_mode` (installs from before Chat) opens in Studio, and with the flag off launch always opens in Studio. Chat's session (`ui_chat_session_v1`, `frontend/lib/chat/session.ts`) keeps the open thread and each thread's composer draft (words, pictures waiting, Continue from here); the chat slice puts it back at launch (`restoreChatSession`), dropping drafts of threads that are gone, and `chat-session-persist.ts` saves it 400 ms after a change and on close. The host stores the pictures' paths relative to the library, and the upload sweep keeps every upload a draft holds (`Db::session_paths`). The Thinking switch is the host's own `chat_thinking` row. Beside it, the composer's Blueprint button (`components/chat/blueprint-picker.tsx`) is the Studio prompt bar's (`components/catalog/blueprint-button.tsx`): it shows the open chat's Blueprint and opens Studio's `BlueprintPickerDialog` listing every image Blueprint that can edit, installed or not (`chatPickerBlueprints` in `lib/chat/model-picker.ts`), with the same install, queued and uninstall buttons and token and licence dialogs. Selecting an installed one saves it to the thread (`chat_set_thread_blueprint`, checked in Rust) and keeps it as `chat_blueprint`, which new chats start with while it can still edit (else the Image tab's Blueprint when it can, else the first installed one that can). Selecting one that isn't installed marks it selected, as in Studio, and it is saved to the chat once its install finishes (`chatBlueprintWanted` in the chat slice). `/chat?thread=<id>` shows the thread rail and the open thread; the Gallery button under the thread list opens the full-screen image gallery (Chat has no Gallery rail). Chat is not a `MediaCategory`: it works with the Image tab's Blueprints and the image gallery, like Tools. How it works: [Chat mode](#chat-mode).

**Creator Mode**: New blueprint / Edit blueprint picks a model family, fills its model slots (Hugging Face or Civitai links) and defaults, and saves to the Catalog as Mine (`blueprints/user/<id>/` in the library folder). The LoRA Creator does the same for LoRA packs. Promoting a user pack into `content/blueprints/` is a manual copy and PR; the app never writes Official files.

## Chat mode

Chat turns a conversation with a local agent into ordinary Jobs on the one queue. The full design is the Chat mode spec, [#391](https://github.com/Jamie-Fairweather/open-gen-studio/issues/391). Its product words (Chat, thread, agent, "keep untouched areas") are in [`CONTEXT.md`](../../CONTEXT.md).

Everything that decides lives in Rust: the screens show the thread and send messages, and leaving the Chat page never stops a turn. The agent runs on the Prompt Tools model (the shared `prompt_tools_model` choice, Qwen3.5 9B or 4B) through ComfyUI, so core rule 1 still holds: the app writes text and reads text back, and ComfyUI does the inference.

### The chat module

`backend/src/chat/`, and the places it hooks into:

| Part                 | Where                                                                                                                                        | What it does                                                                                                                                                                                           |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Agent wire format    | `chat/agent/`                                                                                                                                | A branch as a conversation within the token budget (`context.rs`), the exact text the model reads (`render.rs`), its answer as text plus one tool call (`parse.rs`), the graph and one call (`run.rs`) |
| Picture handles      | `chat/agent/handles.rs`, `chat/turn/history.rs`                                                                                              | `img_1`, `img_2`, … for each picture in the branch. The model never sees a file path                                                                                                                   |
| Tools                | `chat/tools/`                                                                                                                                | The five v1 tools (generate, Edit, inpaint, remove background, upscale): a parsed call becomes queued Jobs or a plain result. Spots safety blocks                                                      |
| Choices              | `chat/choice/`                                                                                                                               | Pure rules: which Blueprints can Edit, which one an Edit switches to (licence terms, VRAM), which upscaler runs, which Blueprint a chat may be on                                                      |
| Turns                | `chat/turn/`                                                                                                                                 | The state machine, the driver, send / retry / edit, and what a turn did (`parts_json`)                                                                                                                 |
| Chat model Job       | `chat/job.rs`                                                                                                                                | `JobKind::Chat`: one model call as a GPU Job, with its status lines ("Loading models…", "Reading the conversation…", "Thinking…")                                                                      |
| Job endings          | `chat/events.rs`                                                                                                                             | The in-app channel from the job runner to the turn driver                                                                                                                                              |
| Threads              | `chat/store.rs`, `db/chat.rs`                                                                                                                | The thread folder, its settings, the branch the screens read, switching and deleting branches; the rows                                                                                                |
| Keep untouched areas | `chat/keep_untouched/` (pure), `generate/keep_untouched.rs` (runs as an Edit's pictures are saved)                                           | Compares an Edit with the thread's original and keeps the original's pixels wherever nothing really changed                                                                                            |
| What's on the card   | `gpu_jobs/vram.rs`                                                                                                                           | Chat model, image model or unknown. `/free` runs only when the next Job needs the other kind                                                                                                           |
| Commands and events  | `commands/chat.rs`, `ipc.rs`                                                                                                                 | Thread IPC, send / retry / edit, the thinking switch, the chat's Blueprint; `chat://thread-updated` and `chat://message-updated`                                                                       |
| Screens              | `frontend/components/chat/`; in `frontend/components/studio/`, `slices/chat.ts` and `bootstrap/host-listeners-chat.ts`; `frontend/lib/chat/` | The page, thread rail and model gate; the chat slice; Job routing; the flag and `isChatJob`                                                                                                            |

### Raw-mode prompt format

ComfyUI's built-in `TextGenerateV2` node runs the agent in **raw mode**. When its `prompt` input starts with `<|im_start|>`, ComfyUI's tokenizer skips its own chat template and reads the text as it is, so the host writes the whole conversation in Qwen3.5's own format. The fixed text is copied word for word from the chat template bundled with ComfyUI v0.46.0 (`qwen35_tokenizer/tokenizer_config.json`, unchanged in v0.48.0), and the raw-mode gate test proved the format ([#392](https://github.com/Jamie-Fairweather/open-gen-studio/issues/392)). The renderer is [`backend/src/chat/agent/render.rs`](../../backend/src/chat/agent/render.rs); its tests compare our text with conversations the template itself rendered (`chat/agent/fixtures/render/`).

```
<|im_start|>system
# Tools … <tools> one JSON schema per line </tools>      ← json.dumps spacing: ", " and ": "
the template's tool-call instructions, up to </IMPORTANT>
our system text: role, context (Blueprints, picture handles), rules, prompt guidance<|im_end|>
<|im_start|>user
<|vision_start|><|image_pad|><|vision_end|>Make the triangle in img_2 purple.<|im_end|>
<|im_start|>assistant
<think>
…
</think>

<tool_call>
<function=edit_image>
<parameter=image>
img_2
</parameter>
…
</function>
</tool_call><|im_end|>
<|im_start|>user
<tool_response>
{"new_image": "img_3", "ok": true}
</tool_response><|im_end|>
<|im_start|>assistant
<think>
                                                         ← thinking off: "<think>\n\n</think>\n\n"
```

- Each `<|image_pad|>` is filled, in order, from the graph's `LoadImage` nodes (`chat/agent/graph.rs`).
- Only the answer after the latest user message gets a `<think>` block, as in the template. Tool results go back as **user** turns holding `<tool_response>`.
- Raw mode ignores the node's `system_prompt` and has no stop strings, so the system turn is ours and the model may keep writing after its call. The parser (`chat/agent/parse.rs`) keeps the first `<tool_call>` and drops the rest. An answer left empty because the reasoning used up the answer length is `ReplyError::OutOfRoom`.
- Curly braces (`{a|b}`, JSON) pass through unchanged: only ComfyUI's web page expands them, not its server. Chat's generate requests also turn wildcards off and never add to the prompt library's recent list.
- Nothing is cached between calls, so every call reads the whole prompt again. The token budget (`chat/agent/context.rs`) keeps it inside the model's 32,768 tokens: pictures go in small (the chat Job shrinks each one to the size the budget gave it before ComfyUI reads it), older pictures shrink and then become a text note, and old turns are dropped oldest first.

### The turn loop

A **turn** is one user message and everything the agent does about it. It runs in Rust, in three parts.

- **The machine** (`chat/turn/machine.rs`) decides what happens next. `TurnMachine::step` takes one `Input` (the user's message, a model reply, a Job ending, a stop, …) and returns the `Action`s to take. It holds no app state and does no I/O, so its tests run with a fake model and fake Jobs. It enforces the limits: at most 4 tool calls and 3 model calls a turn, one retry for a bad call, and one retry with thinking off when the reasoning ran out of room.
- **The driver** (`chat/turn/driver.rs`) runs the machine against the real queue. A command starts a turn (`chat/turn/start.rs` writes the user's message and an empty reply, and moves the thread's head to it). After that, one thread (`chat-turns`) listens on the chat channel and hands each Job ending to its turn. The driver writes the message once per batch of actions, never per token, then sends `chat://message-updated`.
- **Recovery** stops a turn from getting stuck, or from doing something the user can no longer want (below).

```
chat_send_message / chat_retry / chat_edit_message
  → start.rs: user message + empty reply, head moves → Driver::start → Input::UserMessage
  → Action::CallModel: build the conversation (branch + this turn's parts + tool schemas,
      within the budget), queue a JobKind::Chat Job next in line
  → job runner → chat::events → Driver::job_ended → Input::ModelReplied
  → no tool call: the turn ends with the reply's text
  → a tool call: Action::RunTool → chat::tools plans and queues it → Input::ToolQueued
      (inpaint: a Select by name Job first, then Action::QueueFollowUp with its mask)
  → each Job ending → Input::JobEnded: its gallery rows (by job id) become output
      pictures and new handles, named in the step's <tool_response>
  → success: the turn ends with the reply's text, with no second model call
    failure: the model is called again with the error, to say so or try another way
```

Every Job a turn queues goes next in line, ahead of waiting Image work, and is listed in `chat_turn_jobs`. Only listed Jobs drive a turn: a chat Job retried from History carries the chat marker but never wakes a turn that ended. One turn runs per thread at a time.

What recovery covers:

- **Stop.** The Stop button (`chat_stop`, `Driver::stop`) cancels the turn's running Job and every Job it listed that is still waiting or paused, and the reply ends as cancelled ("Stopped."). Pictures already made stay in the thread. Cancelling or clearing one of the turn's Jobs from the queue rail counts as Stop too.
- **Pause and resume.** Pausing one of the turn's Jobs holds the turn: its next step waits until the Job is resumed and ends.
- **Uninstalled mid-turn.** Before each step the driver checks that the chat model and the step's Blueprint are still installed. When one isn't, it sends `Input::Missing` and the turn ends with a plain line naming it.
- **Safety blocks.** A block from the prompt filter or the image check (spotted by `PROMPT_REFUSED` and `IMAGE_BLOCKED`, never by words in a message) ends the turn at once. Its other Jobs are cancelled and no model call follows, so nothing more is made on any Blueprint, Official or Mine.
- **A deleted message.** A turn whose message was deleted under it is stopped, and its Jobs are cancelled. Deleting a thread or a branch is refused while a turn of that thread runs (Stop it first), in Rust as well as on the screens.
- **Moving the library.** While a move holds the gate, no turn starts a new step. The move's drain takes the driver's lock (`Driver::hold_for_move`), so no step is half done when the files move. A move that fails reopens the gate and the turns carry on (`Driver::carry_on_after_move`). Send, Retry, Edit and Stop are refused during the move.
- **Restart.** The driver keeps its turns in memory, so a quit, a crash or a move that worked (it restarts the app) loses them. At launch, after the queue is restored and before the upload sweep, `chat/turn/recover.rs` marks every message still `pending` or `running` as `interrupted` ("This turn was interrupted when the app closed."), keeping its text and pictures, and cancels every Job its turn listed that is still waiting, running or paused.

A Gallery picture deleted while a thread shows it keeps its picture handle (`PictureRef::Deleted`), so the handles after it don't move and older tool results still name the right pictures. The open thread reads itself again on `gallery://deleted` and shows the picture as deleted.

### The V18 tables

Migration V18 (`backend/src/db/migrate.rs`) adds Chat's tables. `db/chat.rs` reads and writes the rows.

| Table                 | What it holds                                                                                                                                                                                                                                                       |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `chat_threads`        | One row per thread: `title`, `head_message_id` (the tip of the branch on screen), `settings_json` (the thread's Blueprint, keep untouched on or off), `archived`                                                                                                    |
| `chat_messages`       | The messages, as a tree through `parent_id`: siblings are branches. `role` (user, assistant, tool), `status` (pending, running, done, failed, cancelled, interrupted), `content`, `parts_json` (what the turn did, with picture handles, never file paths), `error` |
| `chat_turn_jobs`      | Every Job one turn queued, in order (`message_id`, `step`, `job_id`), so Stop can find them all                                                                                                                                                                     |
| `chat_message_assets` | The pictures a message shows or made (`role`: `input`, `output`, `mask`, `change_mask`, `raw_edit`): a `gallery_item_id`, or a `path` for a file in the thread's folder, stored relative to the library                                                             |

V18 also adds two generated columns to `gallery_items`, read out of the metadata like `blueprint_id` (V9) so they can never drift from it: `source_id` (the picture an Edit, Vary, upscale … started from) and `chat_thread_id` (behind the gallery's "From chat" filter).

- Every link to `jobs` and `gallery_items` is `ON DELETE SET NULL`, so deleting from History or the gallery never fails on a chat row; the link is cleared instead.
- `parent_id` has no cascade on purpose. Deleting a branch is one statement over its subtree (`Db::delete_chat_subtree`), never a chain of nested cascades, which a long thread could run past SQLite's trigger-depth limit with.
- Deleting a thread deletes its messages and its folder, `{library}/chat/<thread>/`, and keeps its gallery pictures. The folder holds copies of the thread's inputs and masks (`inputs/`, see [ADR 0003](../adr/0003-chat-input-storage.md)) and keep untouched's raw edits and change masks. It is never under `gallery/` (the rescan would list those files) or `prompt-tools/` (the upload sweep would delete them).

### Routing Job events by origin

Chat queues the same kinds of Job as the Image screens (generate, upscale, Select by name, remove background) plus its own `chat` kind. What tells them apart is the Job's **origin**, not its kind.

1. Every Job a turn queues carries a chat marker in its params, `chat: {threadId, messageId}`. Its pictures keep the marker in their gallery metadata, which the "From chat" tag and filter read.
2. `gpu_jobs::job_chat_ref` reads the marker back. Every `jobs://progress` and `jobs://updated` event, and every `jobs://queue` item, carries it as `chat`.
3. In Rust, the job runner sends one `ChatJobEnded` on the chat channel for every Job with a marker, including a waiting or paused one that was cancelled. The turn driver listens there; nothing on that channel goes to the screens.
4. On the screens, `host-listeners-jobs.ts` checks `isChatJob` (`frontend/lib/chat/job-origin.ts`: kind `chat`, or a marker) before anything else. A chat Job's events go to `host-listeners-chat.ts` and the chat slice, never to the stage, the mask editor or Tools. That is what stops the mask editor deleting a chat Select by name mask it didn't start before the inpaint reads it. The shared Job rail still shows chat Jobs, labelled "Chat".

History leaves `chat` Jobs out (`Db::list_history_page`); the thread shows what the agent did.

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

| Subsystem          | Where                            | What it does                                                                                                             |
| ------------------ | -------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| GPU detection      | `backend/src/gpu/`               | Windows: WMI + DXGI + `nvidia-smi`; picks the vendor and the NVIDIA build                                                |
| Download Manager   | `backend/src/download_manager/`  | SQLite-backed queue, one worker, one job at a time; pause / resume / cancel; history                                     |
| File transfer      | `backend/src/download/`          | `.part` files, `Range` + `If-Range` resume, retries with backoff, SHA-256 checks, error-page rejection                   |
| ComfyUI supervisor | `backend/src/comfy/`             | Install, start / stop, health, crash watch, custom nodes, logs                                                           |
| GPU job queue      | `backend/src/gpu_jobs/`          | Generate, upscale, Prompt Tools, select by name, remove background and Chat share one ComfyUI, so jobs run one at a time |
| Install ledger     | `backend/src/model_assets.rs`    | One row per installed model file; Blueprint / LoRA / upscaler / Prompt Tools readiness                                   |
| Recipe compiler    | `backend/src/recipe/`            | `arch` + Blueprint + settings → ComfyUI API JSON                                                                         |
| Licenses           | `backend/src/catalog_license.rs` | License facts for the built-in catalogs; Blueprint licenses come from their manifests                                    |
| Safety checks      | `backend/src/safety/`            | Prompt filter and image check, on Official Blueprints only                                                               |
| Chat               | `backend/src/chat/`              | The agent's prompt and reply, its tools, the turn loop, threads and keep untouched areas ([Chat mode](#chat-mode))       |
| Updater            | `backend/src/updater.rs`         | Signed in-app updates for the NSIS build ([Releases](./release-version.md#how-updates-reach-people))                     |

A job record (prompt, negative, seed, CFG, Blueprint id, outputs, error, timing, metadata) is saved in SQLite by Rust; the UI listens to Tauri events for live gallery and job status.
