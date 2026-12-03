/**
 * Production Next build without frontend/.env*.local.
 * Those files are for `bun run desktop` / `next dev` only.
 */
import { spawnSync } from "node:child_process"
import { withLocalEnvHidden } from "./hide-local-env.mjs"

// Ctrl+C also reaches `next build`. Without a listener Node would exit at once
// and leave the env files renamed; with one we wait for the build to stop and
// restore them below.
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  process.on(signal, () => {})
}

const status = withLocalEnvHidden("frontend", () => {
  const result = spawnSync("next", ["build", "frontend"], {
    stdio: "inherit",
    shell: true,
  })
  if (result.error) {
    console.error(`[build] Could not run next build: ${result.error.message}`)
  }
  return result.status ?? 1
})

// Exit only after the env files are back: `process.exit` inside the `try`
// would skip its `finally`.
process.exit(status)
