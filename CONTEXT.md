# Open Gen Studio

A local desktop studio for generative media. The app orchestrates installs, jobs, and a gallery; engines perform inference.

## Language

**Engine**:
The underlying AI stack that performs inference.
_Avoid_: backend, model server

**Runtime**:
An installed, managed instance of an Engine. There is one Runtime today; it lives in the Catalog but is not shown as a filtered list.
_Avoid_: Comfy install, portable (as the product word)

**Blueprint**:
An installable capability package the host compiles at generate time. Creator screens are **New blueprint** / **Edit blueprint**.
_Avoid_: workflow, preset, recipe (in product copy)

**Model family**:
The kind of model a Blueprint runs or a LoRA is made for (Flux.1, SDXL, Z-Image), shown by its display name. Code calls it `arch`.
_Avoid_: architecture, arch, raw ids like `z-image` (in product copy)

**Official**:
Origin of Catalog rows that ship with the app — Blueprints, a fixed set of upscalers, ControlNet and style reference models, and Prompt Tools. Shown as a pill, not a list section. There are no Official LoRA packs: the LoRA picker lists Mine packs only, with no pill. Official rows show their model's license and may ask for **License acceptance**; only Official Blueprints get the **Safety checks**.
_Avoid_: bundled, stock, included (as the catalog word)

**Helper LoRA**:
A LoRA an Official Blueprint offers in its own LoRA panel to power one of its features (Qwen Image Edit's 4-step Lightning). It is never in the LoRA picker and runs only on the Blueprints it is for.
_Avoid_: Official LoRA, pack (for a helper)

**Mine**:
Origin of Catalog rows the user added: Blueprints from Creator → My blueprints, and LoRA packs from Creator → My LoRAs. Shown as a pill on Blueprints. What the user adds is theirs to answer for: no license shown, no License acceptance, no Safety checks.
_Avoid_: user pack, local (as the origin word)

**Catalog**:
The single set of installable things: Blueprints, LoRAs, upscalers, ControlNet and style reference models, Prompt Tools, and Runtimes. Each row is **Not installed** or **Installed**. Blueprint, LoRA, and upscaler dialogs show a filter of this set. Runtime and Prompt Tools live in the Catalog but are not shown as a filtered list. Origin is a pill: Official, Mine, or Registry. Not a tab.
_Avoid_: Registry (for the set), Downloads (for the set), Libraries (as the product word), Available (for Not installed)

**Prompt Tools**:
Studio tools that turn an image or a prompt into a better prompt (Image to Prompt, Prompt Enhance). Their weights are Catalog rows, presented on the Tools screens — not as a Catalog dialog filter.
_Avoid_: utility model, Qwen (as the name of the set)

**Not installed**:
A Catalog row the user cannot use yet. Official rows can ship in this state. Registry **Save to catalog** creates this state.
_Avoid_: Available

**Installed**:
A Catalog row that is ready to use.
_Avoid_: Preset (for an installed Blueprint)

**License acceptance**:
The step some Official models need before they download: the maker gates its files on Hugging Face, so the user signs in with a Hugging Face token and accepts the license on the model's Hugging Face page. The app checks it before any file downloads.
_Avoid_: gated (in product copy), terms wall

**Safety checks**:
The light filters the host applies to Official Blueprints only, because some of their licenses require them: a prompt filter, and an image check on jobs that start from a picture. Never applied to a Blueprint the user adds.
_Avoid_: content moderation, NSFW filter (as the product word)

**Registry**:
A future place to add extra Blueprints and LoRAs to the Catalog. Each item can **Save to catalog** (Not installed) or **Save & install** (save, then install via Downloads). Not in the app today.
_Avoid_: Resources, marketplace, using Registry for Official, Mine, the current pickers, Downloads, or the Catalog

**Downloads**:
The queue and history of transfers onto the machine while a Catalog row is being installed.
_Avoid_: Registry (for transfers), Catalog (for the transfer queue)

**First-run**:
The setup wizard that gates the studio until Runtime is ready and the first Official Blueprint is Installed. Finishing it saves `first_run_complete`, which is the only gate: uninstalling Blueprints later never brings First-run back.
_Avoid_: onboarding (as the product word)

**Job**:
A GPU-queue item — generate, upscale, Prompt Tools, select by name, remove background or Chat (one call to the **Agent**'s model). Jobs run one at a time on the one ComfyUI. A Chat turn queues its Jobs next in line, ahead of waiting Image work, and History leaves the Chat kind out (the thread shows what the Agent did). Not a Downloads transfer.
_Avoid_: Downloads (for GPU work), Catalog (for the queue)

**Vary**:
A new take on an existing picture (the picture is the start image, the prompt steers it). Works on every text-to-image Blueprint. Inpaint (repaint under a painted mask) and outpaint (grow the canvas) are Varies on part of the picture.
_Avoid_: img2img (in product copy)

**Edit**:
A new picture made from an existing one as the prompt says ("make the jacket red leather"), keeping the rest. Only on model families that can edit; some need a Blueprint made to edit (Qwen Image Edit 2511).
_Avoid_: Edit blueprint (that is the Creator screen), instruct, Kontext (as the product word)

**Gallery**:
The user's generated outputs with their settings, in the studio's gallery pane and the full-screen gallery.
_Avoid_: library (for outputs), Projects

**Chat mode** (Chat):
One of the app's two modes, picked with the **Studio | Chat** toggle in the titlebar: the user asks the **Agent** in words to make and change pictures, one **Thread** at a time. It works with the Image tab's Blueprints and the image Gallery. Every picture it makes is an ordinary Gallery item with a "From chat" tag. While Chat is the mode, the titlebar nav shows a Chat item (the way back from Downloads or Settings) and the icons both modes share (Downloads, Settings). A mode, not a tab and not a kind of output.
_Avoid_: assistant mode, AI chat, copilot, Chat as a media category, the Chat tab

**Studio mode** (Studio):
The app's other mode: everything that isn't Chat, with full control by hand — the Image tab (and later Video and Audio), Tools and Creator. Its titlebar nav is the one the app always had. Switching to Studio goes back to the last Studio page used.
_Avoid_: advanced mode, pro mode

**Start mode**:
Where the app opens, set in Settings → Start in (`start_in`): **Where I left off** (the default: the mode it was closed in, saved as `ui_last_mode`, on the page it was on), **Studio** or **Chat** (that mode at every launch). Setup asks "How do you want to start?" while Chat mode is switched on; that pick only decides where setup lands and so the first launch after it, and starting in Chat makes setup ask for the chat model too. Installs from before Chat saved no mode, so they open in Studio. With Chat mode off the app always opens in Studio.
_Avoid_: default tab, home page

**Draft**:
What the Chat composer holds for one Thread until it is sent: the words, the pictures waiting to go and the picture picked with Continue from here. Each Thread keeps its own, and so does a new chat; a restart brings them back with the Thread that was open (the Chat session, `ui_chat_session_v1`). Sending clears it, and deleting the Thread drops it.
_Avoid_: unsent message, input state

**Thread**:
One conversation in Chat: the user's messages, the Agent's replies and the pictures they made. Editing or retrying a message adds a branch beside the old one and loses nothing; the thread shows one branch at a time. Buttons and the thread rail call it a chat ("New chat", "Delete chat"). Deleting it keeps its Gallery pictures.
_Avoid_: session, conversation history, project, undo (for a branch)

**Agent**:
The local AI helper in Chat. It runs on the Prompt Tools chat model (Qwen3.5 9B or 4B, one choice shared with Prompt Tools), answers in a sentence or two and uses the app's tools: generate, Edit, inpaint, remove background and upscale. Its calls are Jobs on the same ComfyUI; it has no web access.
_Avoid_: bot, AI, LLM, Qwen (as the name of the helper)

**Keep untouched areas**:
The pass after each Edit in Chat (a thread setting, on by default): it compares the new picture with the thread's original and puts the original's pixels back wherever the edit didn't really change anything, so ten edits in, the background is still the real original. The Gallery keeps the blended picture. When the pass can't help (most of the picture changed, the picture moved, the original is see-through) it is skipped and says why. Inpaint doesn't need it: it already keeps everything outside its mask.
_Avoid_: auto-mask, diff, preserve, blend (in product copy)
