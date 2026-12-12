# Microsoft Store MSIX packaging

Tauri does not emit MSIX. This folder stages the release build and packs an **unsigned** `.msix` for Partner Center. The Store signs it on submission — no paid code-signing certificate required.

Keep the Partner Center product type as **MSIX or PWA app** (not EXE/MSI).

## Prerequisites

1. [winapp CLI](https://learn.microsoft.com/en-us/windows/apps/dev-tools/winapp-cli/):

   ```powershell
   winget install microsoft.winappcli --source winget
   ```

2. Partner Center identity for **Open Gen Studio** → **Product management** → **Product identity**:
   - Package/Identity/Name
   - Package/Identity/Publisher (`CN=...`)
   - Package/Identity/PublisherDisplayName

3. Copy the example identity file and fill it in (gitignored):

   ```powershell
   copy packaging\msix\identity.json.example packaging\msix\identity.json
   ```

## Build Store MSIX

```bash
bun run desktop:pack:msix
```

This runs `tauri build` (with `packaging/tauri.unsigned.conf.json`: the Store updates MSIX installs, so no signed updater files and no signing key are needed), stages `open-gen-studio.exe`, the bundle resources listed in `backend/tauri.conf.json` (`official/blueprints/`, `official/loras/`) and Store logos, then `winapp pack` into:

`packaging/msix/out/OpenGenStudio_<version>_x64.msix`

The resources are copied from their sources in `content/`, the same files `tauri build` bundles. They are never taken from `backend/target/release/`, which keeps files from earlier builds (a deleted Blueprint would ship again).

The pack script **refuses to continue** if staged `official/blueprints/` or `official/loras/` have no `manifest.json` files (an empty catalog fails Store certification on the first-run Blueprint picker). The catalogs live under `official/` because the library keeps its own `blueprints/` and `loras/` folders: a library in the install folder must never share them, or Remove all app data and a data-folder move would take the catalogs along.

The package version comes from the app version (`0.3.0` packs as `0.3.0.0`); set it with `bun run release:version`, never in `identity.json` or `Package.appxmanifest`. Store packs refuse a pre-release version. See [release version bumps](../../docs/contributing/release-version.md#version-format).

Reuse an existing release build (it still stages the current `content/` catalogs):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File packaging/msix/pack.ps1 -SkipBuild
```

## Upload

1. Partner Center → Open Gen Studio → submission → **Packages**
2. Upload the **unsigned** `.msix` from `packaging/msix/out/`
3. Do **not** sign it yourself before Store upload

## Store certification notes

Policy **10.1.2.10** (“crashes at launch”) often means the process starts with
**no visible window**. This app boots with `visible: false` for splash handoff;
Rust setup + the startup overlay both call `show()`, and window-state no longer
persists visibility (so a fresh Store install cannot restore a hidden window).

Also verify on a **clean** machine / VM (or Surface-class iGPU) via local
sideload — not only on a developer PC that already has app data / WebView2 warm.

Declare Partner Center system requirements honestly (min ~16GB RAM / 8GB VRAM);
first-run warns and can be bypassed when hardware is under-spec.

### First-run “Prepare Python” and optional packs

Certification PCs may lack **git** or have flaky PyPI. The install pipeline
hard-fails (Retry) instead of soft-skipping; first-run already requires
internet:

1. **Prepare Python** — copies bundled **VC++ runtime DLLs**
   (`backend/resources/vc140/`) next to portable `python.exe` (MSIX/clean VMs
   cannot rely on System32 alone), then `ensurepip` / get-pip if pip is
   missing. It installs no packages: the ComfyUI runtime is only ComfyUI.
2. **Optional extras** are not part of first run. The managed custom nodes
   (Ultimate SD Upscale, the ControlNet preprocessors, IP-Adapter) each
   install when a feature first needs them: the node via **GitHub codeload
   zip** + `.oga_node_pin` marker (`git` only as fallback), then the pip
   packages it names. SUPIR, SeedVR2 and Prompt Tools run on ComfyUI core
   nodes, so they only download their models.
3. **Long paths** — MSIX AppData under `Packages\…\LocalCache\…` exceeds
   Windows MAX_PATH for pip (junctions are not enough — Python resolves them).
   Default library root is `%USERPROFILE%\Open Gen Studio`. If the library
   root is still under Packages, install unpacks the portable straight into a
   short folder, `%USERPROFILE%\.ogs\cui-<hash>` (`cui-dev-<hash>` for Dev
   builds, one per data root), and leaves a junction at `runtimes\comfyui\portable`.
   Reinstall deletes that folder (and the old shared `.ogs\cui`) and unpacks fresh.

Before Store resubmit, sideload the MSIX on a **clean VM without git** and
confirm first-run completes, then run Ultimate SD Upscale (Refine) once and
install Prompt Tools from the Tools screen.

## Local sideload test (optional)

Self-sign only for installing on your machine (**not** for Store upload):

```bash
bun run desktop:pack:msix:local
```

Reuse an existing release build:

```bash
bun run desktop:pack:msix:local:skip-build
```

Same via the wrapper script:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File packaging/msix/pack-local.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File packaging/msix/pack-local.ps1 -SkipBuild
```

Then install the generated cert (once) and the package:

```powershell
winapp cert install packaging\msix\devcert.pfx
Add-AppxPackage packaging\msix\out\OpenGenStudio_*_x64.msix
```

To install it on another test PC, follow [docs/local-sign.md](../../docs/local-sign.md). It trusts the certificate for app packages only (Trusted People), never as a root authority.

A pre-release app version (e.g. `0.3.0-rc.2`) can be packed this way, as MSIX `0.3.0.2`.

## Also available

`bun run desktop:build` still produces the NSIS setup `.exe` for direct / non-Store distribution, signed for the in-app updater (see [Releases and version bumps](../../docs/contributing/release-version.md)).
