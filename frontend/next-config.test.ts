import { readFileSync } from "node:fs"
import path from "node:path"
import { describe, expect, it } from "vitest"
import nextConfig from "./next.config"

describe("next.config", () => {
  it("builds a static export for the desktop shell", () => {
    expect(nextConfig.output).toBe("export")
  })

  it("keeps Next from writing agent files or stopping agent-run builds", () => {
    expect(nextConfig.agentRules).toBe(false)
    expect(nextConfig.experimental?.agentUpgrade).toBe(false)
  })
})

describe("AGENTS.md", () => {
  it("keeps the repo's own rules outside Next's managed block", () => {
    const text = readFileSync(
      path.resolve(import.meta.dirname, "..", "AGENTS.md"),
      "utf8"
    )
    const end = text.indexOf("<!-- END:nextjs-agent-rules -->")
    const ours = text.indexOf("# Commits and PRs")
    expect(end).toBeGreaterThan(-1)
    expect(ours).toBeGreaterThan(end)
  })
})
