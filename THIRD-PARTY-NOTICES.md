# Third-party notices

Open Gen Studio is licensed under the [Elastic License 2.0](LICENSE). This file lists the third-party things the app ships or downloads. They stay under their own licenses, not ours.

Libraries pulled in as dependencies (npm packages in `package.json`, Rust crates in `backend/Cargo.toml`) keep their own licenses, which ship with each package.

## Shipped inside the app

### Microsoft Visual C++ runtime

- **Files:** `vcruntime140.dll`, `vcruntime140_1.dll`, `msvcp140.dll`, `msvcp140_1.dll`, `msvcp140_2.dll`, `concrt140.dll`, `vcomp140.dll` (x64, version 14.51.36247.0)
- **Where:** [`backend/resources/vc140/`](backend/resources/vc140/README.md), embedded in the app and written next to the portable Python that runs ComfyUI
- **Copyright:** © Microsoft Corporation. All rights reserved.
- **License:** redistributed unmodified as "Distributable Code" of the Microsoft Visual C++ redistributable, under the [Microsoft Visual Studio license terms](https://visualstudio.microsoft.com/license-terms/). The same runtime is available from Microsoft as the [Visual C++ Redistributable](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist).
- **Integrity:** each file is signed by Microsoft, and its SHA-256 is pinned in [`backend/resources/vc140/README.md`](backend/resources/vc140/README.md#pinned-files) and checked by the backend tests.

### Fonts

- **Outfit** (the UI font), © The Outfit Project Authors, and **Geist Mono** (for IDs, paths and seeds), © Vercel, both under the [SIL Open Font License 1.1](https://openfontlicense.org). The build downloads them from Google Fonts (`next/font/google` in `frontend/app/fonts.ts`) and bundles them into the app.

## Downloaded when you install something

The app doesn't ship these. It downloads each one from its maker's own release or repository, pinned to an exact version and checked against a SHA-256 (`backend/src/pins.rs`), when a feature first needs it.

| What                                                                                                                                     | Why the app downloads it                                         | License                                                     |
| ---------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- | ----------------------------------------------------------- |
| [ComfyUI](https://github.com/Comfy-Org/ComfyUI) Windows Portable (with its embedded Python and PyTorch)                                  | The engine that makes every image                                | GPL-3.0 (its bundled packages keep their own licenses)      |
| [ComfyUI_UltimateSDUpscale](https://github.com/ssitu/ComfyUI_UltimateSDUpscale), with its `ultimate-upscale-for-automatic1111` submodule | Ultimate SD Upscale in Refine and Upscale                        | GPL-3.0                                                     |
| [comfyui_controlnet_aux](https://github.com/Fannovel16/comfyui_controlnet_aux)                                                           | Making a depth map, pose or line art from a photo for ControlNet | Apache-2.0 (the preprocessor models it fetches keep theirs) |
| [ComfyUI_IPAdapter_plus](https://github.com/cubiq/ComfyUI_IPAdapter_plus)                                                                | Style references on SD 1.5 and SDXL                              | GPL-3.0                                                     |
| Microsoft [Visual C++ Redistributable](https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist) installer (x64)               | Only on PCs where portable Python still can't start              | Microsoft Visual Studio license terms                       |
| [get-pip](https://github.com/pypa/get-pip)                                                                                               | Only when the portable's own `ensurepip` fails                   | MIT                                                         |
| Python packages from PyPI that a feature above names                                                                                     | Dependencies of those custom nodes                               | Each package's own license                                  |

ComfyUI and these custom nodes run as a separate program the app starts and talks to over a local connection.

## AI models

Every model file is downloaded from Hugging Face, Civitai or GitHub when you install a Blueprint, a LoRA, an upscaler, a ControlNet or style reference model, or a Prompt Tools model. None ship inside the app. Each keeps its maker's license:

- **Official rows show their license in the app**: on each Blueprint card in the Blueprint picker, under the upscaler and ControlNet pickers, on the Prompt Tools install screen, and in **Settings → About**. The license facts live in each Blueprint's `manifest.json` (`content/blueprints/`), each helper LoRA's manifest (`content/loras/`), and `backend/src/catalog_license.rs` for the built-in catalogs. Where a maker gates a model on Hugging Face, you accept its license there before it downloads.
- **Notices a license asks the app to show** are in **Settings → About** (`MODEL_LICENSE_NOTICES` in `frontend/lib/legal.ts`). Today that is Krea 2's: "Krea 2 is licensed under the Krea 2 Community License Agreement. For more information, visit https://krea.ai/krea-2-licensing."
- **The image safety check** uses [Falconsai/nsfw_image_detection](https://huggingface.co/Falconsai/nsfw_image_detection) (Apache-2.0), downloaded with the first Official Blueprint install or on first use.
- **Models you add yourself** (Blueprints and LoRAs from the Creator) are under whatever license their maker chose. Checking it is up to you.
