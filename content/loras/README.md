# Official LoRA packs

Each folder is one logical LoRA with **per-arch variants** (`manifest.json`).

Files download into the shared `models/loras/` library on install/use - manifests are metadata only.

Supported `arch` values match recipe compilers: `krea2`, `z-image`, `flux`, `flux2`, `flux3`, `ideogram4`, `sdxl`, `sd15`, `pony`, `qwen-image`, `illustrious`, `sd3.5`, `chroma`, `moss-image`, `ernie-image`, `qwen-image-2.1`.

**LoRA families:** Pony and Illustrious are SDXL finetunes, so an `sdxl` variant also runs on Pony and Illustrious Blueprints (and a `pony` or `illustrious` variant on the other two) when the pack has no variant of their own. The family of each arch is `loraFamily` in `recipe::arch_profile` (`backend/src/recipe/profile.rs`). A stacked LoRA with no variant for the Blueprint's family is left out, and the LoRA panel says so.

## Manifest rules

- The manifest `id` must match its folder name, and a pack needs at least one variant. Folders starting with `_` are ignored.
- **Trigger words:** the pack's `triggerWords` apply to every variant. A variant that was trained on its own word sets `triggerWords` on the variant instead; that list replaces the pack's for that arch only (see `cinematic-shot`, whose word belongs to its Krea 2 file, and `lenovo-ultrareal`, whose `l3n0v0` belongs to every file but its Krea 2 one).
- **Strength:** `strengthMin` must not be above `strengthMax`, and `defaultStrength` should sit between them. At generate time the strength is kept inside that range, and a stack entry without a strength uses `defaultStrength`.
- **`sha256`:** a variant with a `url` must pin the SHA-256 of the file it downloads (`bun scripts/pin-hashes.mjs` reads it from Civitai / Hugging Face; set `CIVITAI_API_KEY` if Civitai refuses the request). A Hugging Face `url` names a commit (`resolve/<commit>`), never a branch such as `main`; the script pins it. The download is checked against it; a file that doesn't match is deleted and the install fails. A value that isn't 64 hex digits breaks the pack.
- **Mine packs** (saved by the LoRA Creator) follow the same rules, except that a `sha256` is optional: the download is checked when one is set. On save, a CivitAI model page is pinned to its newest version for the variant's arch (or, failing that, its LoRA family), and a Hugging Face branch link to the commit it names now. A variant saved back with the same link and file name keeps a hand-added `sha256`. A manifest with a model page that was never re-saved still installs the version for the variant's arch or family.
- A pack that breaks these rules (or is not valid JSON) is left out of the library and the reason is written to the app log.
- `cargo test` checks every pack in this folder (`every_shipped_lora_pack_is_valid`), including that each variant with a `url` pins a `sha256`.

When adding a new architecture, see [`docs/contributing/adding-model-architectures.md`](../../docs/contributing/adding-model-architectures.md) (LoRA section; pickers use `RECIPE_ARCHES`).
