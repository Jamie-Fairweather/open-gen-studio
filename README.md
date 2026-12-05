<div align="center">

# Open Gen Studio

### **Local image generation that feels like a product, not a science project.**

<p>
  <img src="https://img.shields.io/badge/status-0.2.2-orange?style=for-the-badge" />
  <img src="https://img.shields.io/badge/platform-Windows-blue?style=for-the-badge" />
  <img src="https://img.shields.io/badge/Built%20with-Tauri%202-7C3AED?style=for-the-badge" />
  <img src="https://img.shields.io/badge/license-Elastic%202.0-lightgrey?style=for-the-badge" />
</p>

![Open Gen Studio preview 1](preview1.png)

![Open Gen Studio preview 2](preview2.png)

</div>

---

Most local AI tools make you become the engineer: install Python, hunt weights, wire nodes, babysit a server. Open Gen Studio is the opposite. A beautiful desktop studio where you pick a Blueprint, automatically install what it needs, and generate. The app quietly runs the host (ComfyUI), downloads, and job queue so you can stay focused on making images.

> **Early development (`0.2.2`). Images first; audio, video, and 3D later.**

---

# Why this instead of the alternatives

| If you’ve tried…  | Open Gen Studio is for when you want…                                                       |
| ----------------- | ------------------------------------------------------------------------------------------- |
| **ComfyUI**       | The same power underneath, without living in a node graph every time you make an image      |
| **A1111 / Forge** | A modern, focused UI: curated installs, not a maze of extensions and tabs                   |
| **Cloud apps**    | Private, local, on _your_ GPU, with a polished experience that doesn’t feel like a terminal |

---

# What you get

- 🚀 **One-click Blueprints.** Official packs (Z-Image Turbo, Krea2, Ideogram 4, …) that install models and deps for you
- 🎨 **A studio, not a dashboard.** Prompt, generate, gallery, refine. Calm UI built for making images
- 🧩 **LoRAs & upscale that just work.** Shared libraries across Blueprints, not per-pack scavenger hunts
- ✨ **Smart helpers.** Image to Prompt and Prompt Enhance when you need a push
- 📦 **Bring your own models.** Paste a Hugging Face or CivitAI link, fill the Blueprint, and generate. No node graph, no manual downloads.

> You shouldn’t need a weekend of setup to make one good image. That’s the bar.

---

# Features

|                            |                                                                            |
| -------------------------- | -------------------------------------------------------------------------- |
| 👤 **User Mode**           | Blueprint forms (prompt, size, seed, LoRAs, refine). No node graph.        |
| 📦 **Official Blueprints** | Official Catalog rows; the host compiles a Comfy API graph at generate.    |
| 🛠 **Creator Mode**         | New/Edit blueprint (arch + slots + defaults). No Comfy UI in-app.          |
| 📚 **LoRAs & upscalers**   | Shared across Blueprints (SR / USDU / SeedVR2 / SUPIR).                    |
| 🤖 **Tools**               | Image to Prompt and Prompt Enhance (Qwen3.5 via ComfyUI's TextGenerateV2). |
| ⚙️ **Host**                | Tauri + Rust for SQLite, downloads, GPU detect, Comfy supervision.         |

---

# Stack

| Layer   | Choice                                                |
| ------- | ----------------------------------------------------- |
| Shell   | **Tauri 2**                                           |
| UI      | **Next.js 16 · React 19 · Tailwind 4 · coss**         |
| Host    | **Rust** (`rusqlite`, Blueprint compile, IPC)         |
| IPC     | **Specta / tauri-specta → `frontend/lib/generated/`** |
| Package | **Bun**                                               |

---

# Prerequisites

- Bun
- Rust (stable)
- Tauri deps for your OS
- **Windows + NVIDIA** is the primary ComfyUI path today (official Windows Portable)

---

# Develop

```bash
bun install
bun run desktop          # Tauri + Next (http://localhost:3000)
```

### Useful scripts

```bash
bun run check            # tsc + ESLint + Rust clippy + format + version check
bun run test             # Vitest (frontend + scripts + doc links)
bun run check:full       # check + all Rust tests (cargo test) + Vitest with coverage floor
bun run ipc:types        # regenerate Specta bindings
bun run ipc:check        # fail if frontend/lib/generated/ drifts
bun run desktop:build    # signed NSIS .exe + update files (needs the signing key)
bun run desktop:build:unsigned # NSIS .exe without update files, for local testing
bun run desktop:pack:msix # unsigned MSIX for Microsoft Store (see packaging/msix)
```

---

# Docs

| Doc                                                                            | Purpose                              |
| ------------------------------------------------------------------------------ | ------------------------------------ |
| [Contributing](docs/contributing/README.md)                                    | How-tos + local quality gates        |
| [Desktop development](docs/contributing/desktop-dev.md)                        | Run/debug Tauri + Next locally       |
| [MSIX / Microsoft Store](packaging/msix/README.md)                             | Unsigned Store package via winapp    |
| [Releases and version bumps](docs/contributing/release-version.md)             | Bump the version, cut a release      |
| [Release notes](docs/release-notes/)                                           | Per-version changelog (`0.x.y.md`)   |
| [Coding standards](docs/contributing/coding-standards.md)                      | IPC: Rust → Specta → TypeScript      |
| [Adding a model architecture](docs/contributing/adding-model-architectures.md) | New `RecipeArch` end-to-end          |
| [Glossary](CONTEXT.md)                                                         | Product language                     |
| [Language pass](docs/contributing/language-pass.md)                            | Docs vs later UI from the grill      |
| [Product plan](docs/PLAN.md)                                                   | What ships today, then the roadmap   |
| [GPU support plan](docs/gpu-support-plan.md)                                   | NVIDIA / AMD / Intel roadmap         |
| [Official Blueprints](content/blueprints/README.md)                            | Blueprint manifest layout            |
| [Helper LoRAs](content/loras/README.md)                                        | LoRAs that power a Blueprint feature |

---

# License

[Elastic License 2.0](LICENSE) — free to use, modify, and share for local use. You may **not** offer Open Gen Studio to others as a hosted or managed service. The copyright holder retains the right to operate a commercial hosted product.

Third-party files shipped with the app (such as Microsoft's VC++ runtime DLLs) keep their own licenses: see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

# Status

🟢 **Shipped:** Comfy runtime install, Blueprint compile, Official packs, Creator form, LoRAs, Refine, ControlNet, prompt Tools, gallery/jobs via IPC.

🟡 **Next:** polish, then audio / video / 3D.
