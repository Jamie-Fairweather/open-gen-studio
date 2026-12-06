# Roadmap

What we plan to work on next. Nothing here is in the app yet, and none of it has a date. What ships today is in the [README](../README.md); how the app is built is in [How the app is built](./contributing/architecture.md). Finished work leaves this page (git keeps the history), and each release lists what changed in [`docs/release-notes/`](./release-notes/).

**Day-one promise, still the bar:** pick an Official Blueprint, install it with one click, and make an image, without touching GitHub, Python or a node graph.

## Next

- **Chat mode v1.** A Chat tab, first in the nav, where you ask a local agent in words to make and change pictures with the tools the app already has: generate, Edit, inpaint, remove background and upscale. Each change is a step in a thread you can branch from, every Edit keeps the untouched areas of the original, and every picture lands in the Gallery too. The agent runs on the Prompt Tools model through ComfyUI, so nothing leaves the machine. It is built behind a flag: the agent and its tools, the turn loop with Stop, pause, restart and library-move handling, the conversation screen with its result cards, and the branching controls (switch, retry, edit, delete a version, continue from a picture) are done. What's left before it's switched on: tuning "keep untouched areas" on real edit pairs ([#406](https://github.com/Jamie-Fairweather/open-gen-studio/issues/406)), the memory measurements in [GPU support](./contributing/gpu-support.md#chat-mode-memory) ([#418](https://github.com/Jamie-Fairweather/open-gen-studio/issues/418)), a manual end-to-end check ([#419](https://github.com/Jamie-Fairweather/open-gen-studio/issues/419)), and then turning it on, first in the nav and the default view ([#420](https://github.com/Jamie-Fairweather/open-gen-studio/issues/420)). Design: [#391](https://github.com/Jamie-Fairweather/open-gen-studio/issues/391); how it's built: [How the app is built](./contributing/architecture.md#chat-mode).
- **Test AMD and Intel on real cards.** Their ComfyUI builds are wired in and the app picks them, but nobody has run them on real hardware yet. Until then they are marked experimental. See [GPU support](./contributing/gpu-support.md#still-open).
- **ControlNet for more model families.** It works today on SD 1.5, SDXL (with Pony and Illustrious), Flux.1, Qwen Image and Z-Image. Flux.2, Chroma, Krea 2 and Ideogram 4 come next, where ComfyUI has ControlNet models for them.
- **Qwen Image 2.1 Turbo.** Its template samples a fixed 8-step schedule that the shared Vary, inpaint and Ultimate SD Upscale code can't split yet.

## Later

- **Audio**: speech to text, text to speech and music (for example Whisper, Kokoro, MusicGen). This is when the ComfyUI code becomes one engine behind a shared runtime interface (install, update, start, stop, health, run a job), so a second engine can join.
- **Video**: for example Wan, CogVideoX and HunyuanVideo, with scheduling that knows how much VRAM each job needs.
- **3D**: image or text to 3D (for example Trellis 2), with mesh files (GLB / OBJ) in the gallery and a simple 3D preview.
- **Registry**: a public place to find extra Blueprints and LoRAs and add them to your Catalog (**Save to catalog** or **Save & install**). Installs would still go through Downloads. See [ADR 0001](./adr/0001-catalog-and-registry.md). Official manifests might then also come from GitHub instead of only being bundled.
- **Other platforms**: Linux and macOS, probably through a git clone and an isolated Python environment instead of the Windows portable. Today the app stops at launch on anything but Windows.
- **For power users**: running jobs on another machine, and scripting through a local API.

## Not planned

- A hosted marketplace or cloud database for Catalog rows.
- Training models or LoRAs.
- CPU-only generation as a first-class path for big models.
- Replacing ComfyUI with our own node editor, or shipping frozen `workflow.api.json` files as the main Blueprint format.
- Open community uploads before the Official and Registry publishing steps are solid.
