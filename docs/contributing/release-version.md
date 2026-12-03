# Release version bumps

Keep these sources in sync. They are the only places that define the **app** version (not dependency versions). Desktop About uses Tauri `getVersion()` in production; the fallback constant is only for non-Tauri / test UI.

| File                      | Field                                        | Notes                                              |
| ------------------------- | -------------------------------------------- | -------------------------------------------------- |
| `package.json`            | `"version"`                                  | Root npm/bun package                               |
| `backend/tauri.conf.json` | `"version"`                                  | Shown in installers / Tauri                        |
| `backend/Cargo.toml`      | `[package] version`                          | Rust crate `open-gen-studio`                       |
| `backend/Cargo.lock`      | `name = "open-gen-studio"` package `version` | Only the `[[package]]` block for `open-gen-studio` |
| `frontend/lib/legal.ts`   | `APP_VERSION_FALLBACK`                       | Settings → About fallback string                   |
| `README.md`               | status badge `0.x.y`                         | Shields.io badge near the top                      |

## Manual bump checklist

1. Pick the target semver (no `v` prefix), e.g. `0.2.1`.
2. Update all listed files to that exact string.
3. In `README.md`, update the status shield URL segment, e.g. `badge/status-0.2.0-orange` → `badge/status-<new>-orange`.
4. In `Cargo.lock`, change **only** the `open-gen-studio` package entry:

   ```
   [[package]]
   name = "open-gen-studio"
   version = "<new>"
   ```

   Do not change other crates that share the old version number.

5. Verify the old app version is gone from the listed files (ignore unrelated `0.x.y` in deps, docs, or IPs).
6. Do not bump dependency versions or runtime/engine fields as part of an app version bump.
7. Add release notes at `docs/release-notes/<semver>.md` (see skill `write-release-notes` / existing notes in that folder).

Quick check:

```bash
rg -n '"version": "[0-9]' package.json backend/tauri.conf.json
rg -n '^version = "' backend/Cargo.toml
rg -n -A1 '^name = "open-gen-studio"$' backend/Cargo.lock
rg -n 'APP_VERSION_FALLBACK' frontend/lib/legal.ts
rg -n 'badge/status-' README.md
```

## Release-day note

GitHub Actions CI and issue/PR templates are intentionally deferred until release day. Until then, use the [local quality gates](./README.md#local-quality-gates) (`bun run check`, `bun run test`, `bun run check:full`, `bun run ipc:check`).
