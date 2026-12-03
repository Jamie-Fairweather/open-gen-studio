import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { afterEach, beforeEach, describe, expect, it } from "vitest"
import { withLocalEnvHidden } from "./hide-local-env.mjs"

let dir

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "ogs-env-"))
})

afterEach(() => {
  rmSync(dir, { recursive: true, force: true })
})

const file = (name) => join(dir, name)

describe("withLocalEnvHidden", () => {
  it("hides both local env files while running and restores them after", () => {
    writeFileSync(file(".env.local"), "A=1")
    writeFileSync(file(".env.production.local"), "B=2")

    const status = withLocalEnvHidden(dir, () => {
      expect(existsSync(file(".env.local"))).toBe(false)
      expect(existsSync(file(".env.production.local"))).toBe(false)
      return 3
    })

    expect(status).toBe(3)
    expect(readFileSync(file(".env.local"), "utf8")).toBe("A=1")
    expect(readFileSync(file(".env.production.local"), "utf8")).toBe("B=2")
    expect(existsSync(file(".env.local.build-bak"))).toBe(false)
  })

  it("restores the files when the build throws", () => {
    writeFileSync(file(".env.local"), "A=1")

    expect(() =>
      withLocalEnvHidden(dir, () => {
        throw new Error("build failed")
      })
    ).toThrow("build failed")

    expect(readFileSync(file(".env.local"), "utf8")).toBe("A=1")
    expect(existsSync(file(".env.local.build-bak"))).toBe(false)
  })

  it("recovers a backup left by a killed build", () => {
    writeFileSync(file(".env.local.build-bak"), "A=1")

    withLocalEnvHidden(dir, () => {
      expect(existsSync(file(".env.local"))).toBe(false)
    })

    expect(readFileSync(file(".env.local"), "utf8")).toBe("A=1")
    expect(existsSync(file(".env.local.build-bak"))).toBe(false)
  })

  it("does nothing when there are no local env files", () => {
    expect(withLocalEnvHidden(dir, () => 0)).toBe(0)
    expect(existsSync(file(".env.local"))).toBe(false)
  })
})
