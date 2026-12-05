# Desktop development

How to run and debug the Tauri + Next desktop app locally.

## Start

```bash
bun install
bun run desktop          # Tauri shell + Next on http://localhost:3000
```

`desktop` is the normal day-to-day path: Rust host (downloads, SQLite, Comfy supervision, IPC) plus the React UI. Primary supported path today is **Windows + NVIDIA** (official ComfyUI Windows Portable).

**Dev builds optimise dependencies.** `backend/Cargo.toml` sets `[profile.dev.package."*"] opt-level = 3`, so every dependency is built optimised in dev builds and tests too, while the app crate itself keeps the dev default and still rebuilds quickly. Without it, LZMA decoding and SHA-256 run 20–50x slower in `tauri dev`: checking the 2 GB ComfyUI archive took about a minute, Extract took hours and checking a 12 GB model after its download about 5 minutes. The cost is a longer first dev build (and one after `cargo clean` or a dependency update), since the dependencies are compiled with optimisations once.

## When to use which gate

| Command                 | Use when                                                                            |
| ----------------------- | ----------------------------------------------------------------------------------- |
| `bun run check`         | Before a PR-sized change: `tsc`, ESLint, Rust clippy, format and version checks     |
| `bun run test`          | Vitest: frontend helpers, hooks and components, plus `scripts/` tests and doc links |
| `bun run test:coverage` | Same suite + V8 coverage report (`coverage/index.html`); fails below the floor      |
| `bun run format:check`  | Prettier `--check` on the repo and `cargo fmt --check`; `bun run format` fixes both |
| `bun run check:full`    | `check` + all Rust tests (`cargo test`) + Vitest with the coverage floor            |
| `bun run ipc:types`     | After changing Specta/IPC types in Rust: regenerates and formats the bindings       |
| `bun run ipc:check`     | Fail if generated bindings drifted without a regen                                  |

**Coverage:** `bun run test:coverage` reports V8 coverage for app frontend (excludes generated bindings, `components/ui`, `.next`, config/d.ts, test helpers, re-export barrels). Open `coverage/index.html`. `vitest.config.ts` sets a floor (`coverage.thresholds`) just under today's numbers, so `test:coverage` and `check:full` fail when coverage drops (the floor is for the whole suite, so a run filtered to a few files falls below it). It is a floor against losing tests, not a target to climb: raise it only when coverage has grown for real. Use the report to find untested behaviour: each test checks one thing a user or caller relies on and is named for it, drives real components rather than stand-ins that call a prop, and asserts the result. Don't add a test only to reach a line.

Pre-commit (husky) runs `typecheck`, then lint-staged on staged files only (ESLint `--fix` on staged `frontend` JS/TS files, Prettier, `cargo fmt` on staged Rust) and adds their fixes to the commit. Commit messages go through commitlint. CI runs the full gates on every PR (see [Quality gates](./README.md#quality-gates)).

## Logs and single instance

- Dev (debug) builds run under their own bundle identifier, `studio.opengen.dev` (release builds keep `studio.opengen` from `tauri.conf.json`; see `BUNDLE_ID` in `backend/src/app_paths.rs`). So a dev build has its own logs, WebView data and window state, and can run beside an installed release.
- Every build writes an Info-level rotating log (five 5 MB files at most) to the OS app log folder: on Windows `%LOCALAPPDATA%\studio.opengen\logs` (`studio.opengen.dev` for dev builds). Dev builds write `open-gen-studio-dev.log` (and to the terminal), release builds `open-gen-studio.log`. **Settings → About → Open logs folder** opens it.
- Only one copy of each build runs at a time; a second launch focuses the running window and exits. The lock follows the bundle identifier, so one dev build and one release build can run side by side.
- The app only runs on Windows. On macOS or Linux it stops at launch with a "Windows only" message (`startup::exit_if_unsupported_platform`); for UI work there, `bun run dev` serves the frontend in a browser.

## Where data lives

- **Library** (models, ComfyUI, gallery, database): new installs default to `%LOCALAPPDATA%\Open Gen Studio` (`Open Gen Studio Dev` for dev builds), so tens of GB never sync with a roaming profile. Installs whose library already sits in `%APPDATA%\Open Gen Studio` keep it there. MSIX installs default to `%USERPROFILE%\Open Gen Studio`. Users can pick another folder in Settings, as long as it is empty or already holds only a library: a whole drive, a folder with other files in it, or one of the user's own folders (home, Documents, Downloads, …) is refused, because the app finds its files there by name (a home-folder library's `downloads` would be the user's Downloads).
- **Locator** `%APPDATA%\Open Gen Studio`: `data-root.json` (which folder is the library) and `move-leftovers.json` (old copies a move couldn't delete).
- **Short ComfyUI trees** `%USERPROFILE%\.ogs\cui-*`, only for installs too deep for pip.
- **Tauri's own folders** `%APPDATA%\studio.opengen` and `%LOCALAPPDATA%\studio.opengen` (logs, WebView data, window state; `studio.opengen.dev` for dev builds).

**Settings → Storage** shows space by category, frees unused model files, unfinished downloads, old library copies, the kept ComfyUI installer and Image to Prompt uploads, lists installed upscalers, the optional custom nodes and the Prompt Tools model with an **Uninstall** each (`uninstall_catalog_row`, the same rules as Blueprint and LoRA Uninstall), and has **Remove all app data**. That quits the app and runs `open-gen-studio.exe --remove-app-data --wait-pid <pid>` to delete all of the above (only the app's own entries inside a folder the user picked) and the saved tokens. The NSIS uninstaller runs the same clean-up when "Delete the application data" is ticked (`packaging/nsis/hooks.nsh`). Never run it against your real data while testing.

## Tokens and settings

HF / CivitAI tokens and paths live in the in-app **Settings** UI and the host credential store — not in `.env` for day-to-day desktop use. Release builds save tokens under the service name `Open Gen Studio`, dev builds under `Open Gen Studio Dev` (`secrets.rs`), so a dev build never sees or clears a release build's tokens. If installs fail with gated models, open Settings and set the matching token, then retry the Blueprint or LoRA download.

## Preview the Hardware first-run step

Machines that meet min specs skip that screen. To force it in dev:

1. Copy `frontend/.env.example` → `frontend/.env.local`
2. Set `NEXT_PUBLIC_FORCE_FIRST_RUN_SPECS=1`
3. Restart `bun run desktop`

That re-opens first-run and lands on Hardware even when RAM/VRAM are fine. **Continue anyway** still advances for the session; each app restart shows Hardware again while the flag is on.

`frontend/.env*.local` is ignored by `bun run build` / `bun run desktop:build` so local preview flags are never baked into the packaged app.

## Related

- [Coding standards](./coding-standards.md) — IPC: Rust → Specta → TypeScript
- [Architecture catalog](./architecture-catalog.md) — shipped vs candidate arches
- [Contributing index](./README.md) — full guide list + quality gates
