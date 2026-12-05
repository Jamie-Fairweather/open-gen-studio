/**
 * The Next dev server stays on the loopback address (docs/contributing/desktop-dev.md):
 * `bun run dev` binds 127.0.0.1 instead of Next's default of every network interface, and
 * the Tauri window's `devUrl` points at the same host and port, so `bun run desktop`
 * still finds it.
 */
import { readFileSync } from "node:fs"
import { join, resolve } from "node:path"
import { describe, expect, it } from "vitest"

const REPO_ROOT = resolve(import.meta.dirname, "..")

/** A JSON file from the repo, parsed. */
function json(...parts) {
  return JSON.parse(readFileSync(join(REPO_ROOT, ...parts), "utf8"))
}

const devScript = json("package.json").scripts.dev
const devUrl = new URL(json("backend", "tauri.conf.json").build.devUrl)

describe("Next dev server", () => {
  it("binds only the loopback address", () => {
    expect(devScript).toMatch(/^next dev frontend\b/)
    expect(devScript).toMatch(/(?:-H|--hostname) 127\.0\.0\.1(?:\s|$)/)
  })

  it("is where the Tauri window looks for it", () => {
    expect(devUrl.protocol).toBe("http:")
    expect(devUrl.hostname).toBe("127.0.0.1")
    const port = devScript.match(/(?:-p|--port) (\d+)/)?.[1] ?? "3000"
    expect(devUrl.port).toBe(port)
  })
})
