# LoRA packs: helper LoRAs and Mine packs

The LoRA manifest format, for the two kinds of LoRA pack the app knows: **helper LoRAs** (the Official folders here) and **Mine packs** (the user's own, saved by the LoRA Creator into `loras/user/` in the library folder).

The app ships **no LoRA packs to pick**. The LoRA picker lists only the user's own (Mine) packs, which they add in Creator → LoRA. The folders here are **helper LoRAs**: each one powers a feature of the Official Blueprints its `helperFor` names, and is offered in those Blueprints' LoRA panel only (never in the picker). Today that is `qwen-edit-lightning`, Qwen Image Edit 2511's 4-step Lightning LoRA.

The Official LoRA packs `age-slider`, `cinematic-shot` and `lenovo-ultrareal` were removed (#299). Their downloads show in Settings → Storage as unused model files, a saved LoRA stack drops them with a one-time notice (`frontend/lib/retired-loras.ts`), and Reuse settings on an image made with one loads without it and says so.

Each folder is one logical LoRA with **per-arch variants** (`manifest.json`). Files download into the shared `models/loras/` library on install/use - manifests are metadata only.

Supported `arch` values match recipe compilers: `krea2`, `z-image`, `flux`, `flux2`, `flux3`, `ideogram4`, `ideogram4.6`, `sdxl`, `sd15`, `pony`, `qwen-image`, `illustrious`, `sd3.5`, `chroma`, `moss-image`, `ernie-image`, `qwen-image-2.1`.

**LoRA families:** Pony and Illustrious are SDXL finetunes, so an `sdxl` variant also runs on Pony and Illustrious Blueprints (and a `pony` or `illustrious` variant on the other two) when the pack has no variant of their own. The family of each arch is `loraFamily` in `recipe::arch_profile` (`backend/src/recipe/profile.rs`). A stacked LoRA with no variant for the Blueprint's family is left out, and the LoRA panel says so.

## Manifest rules

- The manifest `id` must match its folder name, and a pack needs at least one variant. Folders starting with `_` are ignored.
- **`helperFor` (Official only, required):** the Official Blueprint ids this helper powers, e.g. `"helperFor": ["qwen-image-edit-2511"]`. The LoRA panel of each one offers it with its own Add row (name, description, license), and the host refuses it on any other Blueprint (`loras::user::check_helper`), even one of the same arch. `cargo test` (`every_shipped_lora_pack_is_a_helper_for_a_shipped_blueprint_it_runs_on`) checks that every pack here names at least one shipped Blueprint that takes LoRAs and whose arch one of its variants runs on. A Mine pack that copies the field is still an ordinary pick: the field is ignored there.
- **Trigger words:** the pack's `triggerWords` apply to every variant. A variant that was trained on its own word sets `triggerWords` on the variant instead; that list replaces the pack's for that arch only.
- **Strength:** `strengthMin` must not be above `strengthMax`, and `defaultStrength` should sit between them. At generate time the strength is kept inside that range, and a stack entry without a strength uses `defaultStrength`.
- **`sha256`:** a variant with a `url` must pin the SHA-256 of the file it downloads (`bun scripts/pin-hashes.mjs` reads it from Civitai / Hugging Face; set `CIVITAI_API_KEY` if Civitai refuses the request). A Hugging Face `url` names a commit (`resolve/<commit>`), never a branch such as `main`; the script pins it. The download is checked against it; a file that doesn't match is deleted and the install fails. A value that isn't 64 hex digits breaks the pack.
- **`license` (Official only, required on every variant):** the license of that variant's file, shown on the helper's row in the LoRA panel. Each variant is its own file, usually built on a base model with its own license, so the license sits on the variant, not the pack. Same shape as a Blueprint's `license` (see [`content/blueprints/README.md`](../blueprints/README.md)):

  ```json
  "license": {
    "name": "Apache-2.0",
    "url": "https://huggingface.co/lightx2v/Qwen-Image-Edit-2511-Lightning",
    "commercialUse": "yes",
    "terms": "Free for any use, including commercial."
  }
  ```

  - `name`: the base model's license, as the model page shows it (Flux.1 Dev's, Krea 2's, Apache-2.0 for Z-Image, …).
  - `url` (https): where to read it. For a Civitai file, its version page (`https://civitai.com/models/<model>?modelVersionId=<version>`), which shows both the base model's license and the creator's permissions.
  - `commercialUse`: `yes`, `no`, `revenueCap` or `unclear`, the same as Blueprints and the same badge. Judge it by the base model's license first (a Flux.1 Dev file is `no`, a Krea 2 file `revenueCap`, whatever the creator allows), then the creator's permissions.
  - `terms`: one plain line, including what the creator asks (credit, no reselling the LoRA).

  No helper LoRA has a license to accept on Hugging Face: a LoRA only runs on a Blueprint of its arch, whose install already asked for that. `cargo test` (`every_shipped_lora_pack_is_valid`) refuses an Official variant without a filled-in `license`. The LoRA Creator has no field for it: a Mine pack never saves one, and one copied into a Mine manifest by hand is ignored (the picker shows no license for it).

- **Mine packs** (saved by the LoRA Creator) follow the same rules, except that a `sha256` is optional (the download is checked when one is set) and `helperFor` and `license` don't apply. On save, a CivitAI model page is pinned to its newest version for the variant's arch (or, failing that, its LoRA family), and a Hugging Face branch link to the commit it names now. A variant saved back with the same link and file name keeps a hand-added `sha256`. A manifest with a model page that was never re-saved still installs the version for the variant's arch or family.
- A pack that breaks these rules (or is not valid JSON) is left out of the library and the reason is written to the app log.
- `cargo test` checks every pack in this folder (`every_shipped_lora_pack_is_valid`), including that each variant with a `url` pins a `sha256`.

When adding a new architecture, see [`docs/contributing/adding-model-architectures.md`](../../docs/contributing/adding-model-architectures.md) (LoRA section; pickers use `RECIPE_ARCHES`).
