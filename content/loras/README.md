# Official LoRA packs

Each folder is one logical LoRA with **per-arch variants** (`manifest.json`).

Files download into the shared `models/loras/` library on install/use - manifests are metadata only.

Supported `arch` values match recipe compilers: `krea2`, `z-image`, `flux`, `flux2`, `ideogram4`, `sdxl`, `sd15`, `pony`, `qwen-image`, `illustrious`, `sd3.5`, `chroma`.

## Manifest rules

- The manifest `id` must match its folder name, and a pack needs at least one variant. Folders starting with `_` are ignored.
- **Trigger words:** the pack's `triggerWords` apply to every variant. A variant that was trained on its own word sets `triggerWords` on the variant instead; that list replaces the pack's for that arch only (see `cinematic-shot`, whose word belongs to its Krea 2 file).
- **Strength:** `strengthMin` must not be above `strengthMax`, and `defaultStrength` should sit between them. At generate time the strength is kept inside that range, and a stack entry without a strength uses `defaultStrength`.
- A pack that breaks these rules (or is not valid JSON) is left out of the library and the reason is written to the app log.
- `cargo test` checks every pack in this folder (`every_shipped_lora_pack_is_valid`).

When adding a new architecture, see [`docs/contributing/adding-model-architectures.md`](../../docs/contributing/adding-model-architectures.md) (LoRA section; pickers use `RECIPE_ARCHES`).
