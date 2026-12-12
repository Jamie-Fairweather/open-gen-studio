<div align="center">

# Open Gen Studio

### **Make images on your own PC, without the science project.**

<p>
  <img src="https://img.shields.io/badge/status-0.6.0--rc.1-orange?style=for-the-badge" />
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-blue?style=for-the-badge" />
  <img src="https://img.shields.io/badge/license-Elastic%202.0-lightgrey?style=for-the-badge" />
</p>

![Open Gen Studio preview 1](preview1.png)

![Open Gen Studio preview 2](preview2.png)

</div>

---

Open Gen Studio is a desktop app for making AI images on your own graphics card. You pick a model, it installs everything that model needs, and you start making pictures. No Python, no node graphs, no hunting for files.

> **Early development (`0.6.0-rc.1`). Images only for now; audio, video and 3D may come later.**

## Why use it

- **It sets itself up.** Most local AI tools make you install Python, find model files and wire up a node graph. Here you pick a **Blueprint** (a ready-made model setup) and the app downloads and installs it for you.
- **It stays private.** Your prompts and pictures never leave your PC. There is no account and no subscription.
- **It feels like a studio.** A calm, dark workspace built around your image, not a dashboard full of settings.
- **The power is still there.** Underneath it runs [ComfyUI](https://github.com/Comfy-Org/ComfyUI), the engine many power users already trust. The app installs and runs it for you, out of sight.

## What you can do

**Create**

- Type a prompt and generate. Make several at once, each with its own seed, and compare them in a grid.
- Keep and search your prompts, add a style with one click (Photo, Cinematic, Anime…), and use wildcards like `{red|blue}` to vary each image.
- Add **LoRAs** (small add-on files that teach a model a style or subject) that you bring yourself.
- Guide the picture with a **ControlNet** (follow the edges, depth or pose of another image) or a **style reference** (copy the look of another image), on the models that support them.
- Draw **layout boxes** to put things where you want them ("a red car" here, "a dog" there), on FLUX 3.

**Edit**

- **Vary**: make a new take on any picture.
- **Edit**: change a picture with words ("make the jacket red leather"), on the models made for it.
- **Inpaint**: repaint only the part you brush over. **Outpaint**: grow the canvas and fill in the new edges.
- **Select by name**: type what to select ("the dog") and the mask is drawn for you.
- **Remove background**: keep the main subject on a see-through background.

**Upscale**

- Make any picture bigger and sharper, with a choice of upscalers, from a simple 4x upscale to detail-adding refiners.

**Chat**

- Ask for a picture in words, and a local helper makes it with the app's own tools: generate, Edit, inpaint, remove background and upscale.
- Keep asking for changes ("make it night", "now bigger"). By default, each Edit keeps the parts you didn't ask to change.
- Edit or retry any message to try another branch, without losing the old one. Every picture lands in the Gallery too.
- Switch between **Studio** and **Chat** with the toggle in the titlebar. Setup asks which one to start in, and Settings → Start in picks where the app opens.
- It runs on your PC with the same local Qwen3.5 model as Prompt Tools.

**Prompt Tools**

- **Image to Prompt**: turn one to six pictures into a prompt, written the way your chosen model likes.
- **Prompt Enhance**: turn a short idea into a full, detailed prompt.
- Both run on your PC with a local Qwen3.5 model.

**Gallery**

- Every image is saved with its settings. Search by prompt, filter by favourites, Blueprint or date, and open it full screen.
- From any image: Vary, Edit, Inpaint, Upscale, Remove background, reuse its prompt or all its settings, copy it, or drag it into another app.

**Creator**

- Make your own Blueprint from a Hugging Face or Civitai model link: pick the model family, paste the links, save. It shows up next to the Official ones as **Mine**.
- Add your own LoRAs the same way.

## What you need

- **Windows 10 (version 2004 or newer) or Windows 11.** The app runs only on Windows for now.
- **A graphics card.** NVIDIA is recommended and the best tested.
  - **8 GB of graphics memory (VRAM)** is the minimum; **16 GB or more** is comfortable. A few large models need 24 GB.
  - AMD (Radeon RX 7000 or newer) and Intel (Arc) builds are included but haven't been tested on real cards yet, so treat them as experimental.
- **16 GB of RAM** minimum, 32 GB comfortable.
- **Disk space:** at least 50 GB free; 400 GB is comfortable. Models are big, and every Blueprint you install adds its own.
- **An internet connection** for setup and downloads. Making images works offline once things are installed.

The app checks your PC on first run and warns you if it's below these numbers. You can carry on anyway.

## Getting started

1. **Download** the installer (`Open-Gen-Studio_<version>_x64-setup.exe`) from the [latest release](https://github.com/Jamie-Fairweather/open-gen-studio/releases/latest) and run it. Windows SmartScreen may warn you the first time, because the installer isn't code-signed yet; choose **More info → Run anyway**.
2. **Pick where to keep your files.** Models, ComfyUI and your gallery all live in one folder. Choose a drive with plenty of space.
3. **Pick your graphics card**, if your PC has cards from more than one maker.
4. **Pick your first Blueprint.** The app suggests ones that fit your card.
5. **Some models need a free Hugging Face account.** Their makers ask you to accept their license on [Hugging Face](https://huggingface.co) first. If you pick one, the app asks for a Hugging Face token (a key that proves it's you), opens the model's page so you can accept the license, and checks it before anything downloads. Z-Image Turbo needs no account.
6. **Wait for the install.** The app downloads ComfyUI and your model. This can take a while the first time.
7. **Type a prompt and press Generate.**

You can install more Blueprints any time from the Blueprint picker in the studio.

## Official Blueprints

These come with the app. Each one installs with a click. The license is the model maker's, not ours: the app shows it on each Blueprint, so check it before using images commercially.

| Blueprint                      | Good at                                                                   | VRAM  | Hugging Face account | License                                                                                 |
| ------------------------------ | ------------------------------------------------------------------------- | ----- | -------------------- | --------------------------------------------------------------------------------------- |
| Z-Image Turbo                  | Fast, solid everyday images; English and Chinese prompts                  | 8 GB  | No                   | Apache-2.0: free for any use, including commercial                                      |
| Z-Image Base                   | Full-quality Z-Image with finer detail; slower than Turbo                 | 12 GB | No                   | Apache-2.0: free for any use, including commercial                                      |
| FLUX 3 Image Klein             | Top-quality pictures in a small model; edits pictures from your words     | 8 GB  | Yes                  | FLUX Kommunity License: commercial use only under US$5M revenue a year                  |
| Flux.2 [klein] 4B              | Small, fast Flux.2 in four steps; edits pictures from your words          | 12 GB | No                   | Apache-2.0: free for any use, including commercial                                      |
| Flux.2 Dev                     | Sharp, modern results from the full Flux.2                                | 16 GB | Yes                  | FLUX [dev] Non-Commercial License: unclear for commercial images                        |
| Flux.1 Dev                     | Realistic photos and following detailed prompts                           | 12 GB | Yes                  | FLUX.1 [dev] Non-Commercial License: non-commercial                                     |
| Krea 2 Turbo                   | Fast, natural-looking images that follow the prompt well                  | 8 GB  | Yes                  | Krea 2 Community License: commercial use only under US$1M revenue                       |
| Krea 2 RAW                     | Full-quality Krea 2 for maximum detail; slower than Turbo                 | 12 GB | Yes                  | Krea 2 Community License: commercial use only under US$1M revenue                       |
| Ideogram 4.6                   | Readable text and clean layouts; edits pictures from your words           | 16 GB | Yes                  | Ideogram Non-Commercial Model Agreement: commercial use only under US$1M revenue a year |
| Ideogram 4                     | Readable text in images and clean layouts                                 | 16 GB | Yes                  | Ideogram 4 Non-Commercial License: non-commercial                                       |
| Qwen Image 2512                | Readable text in many languages, lifelike people, detailed layouts        | 16 GB | No                   | Apache-2.0: free for any use, including commercial                                      |
| Qwen Image 2512 Fast           | Qwen Image 2512 in four steps, with a little less fine detail             | 16 GB | No                   | Apache-2.0: free for any use, including commercial                                      |
| Qwen Image Edit 2511           | Editing a picture from your words while keeping people and products alike | 16 GB | No                   | Apache-2.0: free for any use, including commercial                                      |
| Qwen Image 2.1 (research only) | Strong text and layout, for research only                                 | 16 GB | No                   | Qwen Research License: non-commercial                                                   |
| ERNIE-Image                    | Long, detailed prompts and text, with a negative prompt                   | 24 GB | No                   | Apache-2.0: free for any use, including commercial                                      |
| ERNIE-Image Turbo              | Polished pictures and readable text in eight steps                        | 24 GB | No                   | Apache-2.0: free for any use, including commercial                                      |
| MOSS-Image                     | Detailed pictures and clean poster text from a small model                | 12 GB | No                   | Apache-2.0: free for any use, including commercial                                      |
| Chroma1-HD                     | Flux-style detail with a classic negative prompt                          | 12 GB | No                   | Apache-2.0: free for any use, including commercial                                      |
| RealVisXL V5.0                 | Photoreal people, places and products (SDXL)                              | 8 GB  | No                   | CreativeML Open RAIL++-M: commercial use within its use rules                           |
| Animagine XL 4.0               | Anime pictures from Danbooru-style tags (SDXL)                            | 8 GB  | No                   | CreativeML Open RAIL++-M: commercial use within its use rules                           |
| Pony Diffusion V6 XL           | Anime and characters                                                      | 8 GB  | No                   | Modified Fair AI Public License: no use in paid apps or sites                           |

VRAM is the least graphics memory each one needs. On NVIDIA RTX 20-series cards and newer, some Blueprints download smaller versions of their files that need less.

**Models you add yourself are your responsibility.** Blueprints and LoRAs you make in the Creator aren't checked by us: their licenses and what you make with them are up to you. The app applies its light safety checks (a prompt filter, and an image check when you start from a picture) only to Official Blueprints, because some of their licenses require it.

## Privacy

Everything runs on your PC. Your prompts and images stay on it. There is no account, no tracking and no analytics.

The app only goes online to:

- **download** what you install: ComfyUI, models, and the extras some features need;
- **check your tokens** with Hugging Face or Civitai, and check that you've accepted a model's license, when you install a model that needs it;
- **check for updates** on GitHub.

Your Hugging Face and Civitai tokens are kept in the Windows credential store, not in a plain file.

## Updates

The app updates itself. A little after it starts (or when you press **Settings → About → Check for updates**), it looks for a newer release. If there is one, it shows you what changed and offers **Install and restart**. If an image or a download is still running, it asks first and waits for it to finish. Your prompt and gallery stay as they were. Updates are signed, and the app checks the signature before installing.

Test builds (release candidates) don't update themselves. Version 0.2.2 and older had no updater, so install 0.3.0 by hand once; it updates itself from then on.

## For developers

Want to build it, fix something or add a model? Start with the [contributing guides](docs/contributing/README.md). The [roadmap](docs/ROADMAP.md) says what's next.

## License

[Elastic License 2.0](LICENSE). You can use, change and share Open Gen Studio. You may **not** offer it to others as a hosted or managed service.

Models you download keep their makers' licenses. Third-party files shipped with or downloaded by the app keep their own licenses: see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
