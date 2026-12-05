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
A GPU-queue item — generate, upscale, Prompt Tools, select by name or remove background. Jobs run one at a time on the one ComfyUI. Not a Downloads transfer.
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
