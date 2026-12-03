/**
 * Hide `.env*.local` files from a production build and always put them back.
 * Those files are for `bun run desktop` / `next dev` only.
 */
import { existsSync, renameSync } from "node:fs"
import { join } from "node:path"

/** Local env files that must not reach a production build. */
export const LOCAL_ENV_FILES = [".env.local", ".env.production.local"]

/**
 * Rename each local env file in `dir` to `<name>.build-bak`, call `run`, and
 * rename them back when `run` returns or throws. Returns what `run` returns.
 *
 * A `.build-bak` left by a build that was killed mid-run is restored first.
 */
export function withLocalEnvHidden(dir, run) {
  const moved = []
  for (const name of LOCAL_ENV_FILES) {
    const live = join(dir, name)
    const bak = join(dir, `${name}.build-bak`)
    if (existsSync(bak) && !existsSync(live)) renameSync(bak, live)
    if (existsSync(live)) {
      renameSync(live, bak)
      moved.push([bak, live])
    }
  }
  try {
    return run()
  } finally {
    for (const [bak, live] of moved) {
      if (existsSync(bak)) renameSync(bak, live)
    }
  }
}
