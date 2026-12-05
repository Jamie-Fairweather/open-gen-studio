import { readFileSync } from "node:fs"
import { join, resolve } from "node:path"
import { describe, expect, it } from "vitest"
import {
  bumpVersion,
  currentVersion,
  msixVersion,
  parseSemver,
  readVersions,
  VERSION_SITES,
} from "./release-version.mjs"

const REPO_ROOT = resolve(import.meta.dirname, "..")

/** Trimmed copies of every versioned file, in the line endings git checks out on Windows. */
function fixtureFiles(version = "0.2.2", eol = "\n") {
  const files = {
    "package.json": [
      "{",
      '  "name": "open-gen-studio",',
      `  "version": "${version}",`,
      '  "devDependencies": {',
      '    "vitest": "^4.1.10"',
      "  }",
      "}",
    ],
    "backend/tauri.conf.json": [
      "{",
      '  "productName": "Open Gen Studio",',
      `  "version": "${version}",`,
      '  "plugins": { "x": { "version": "9.9.9" } }',
      "}",
    ],
    "backend/Cargo.toml": [
      "[package]",
      'name = "open-gen-studio"',
      'authors = ["you"]',
      `version = "${version}"`,
      "",
      "[dependencies]",
      'serde = { version = "1.0" }',
    ],
    "backend/Cargo.lock": [
      "[[package]]",
      'name = "crypto-common"',
      'version = "0.2.2"',
      "",
      "[[package]]",
      'name = "open-gen-studio"',
      `version = "${version}"`,
      "dependencies = [",
      ' "serde",',
      "]",
    ],
    "frontend/lib/legal.ts": [
      "/** Shown when Tauri `getVersion` is unavailable. */",
      `export const APP_VERSION_FALLBACK = "${version}"`,
    ],
    "README.md": [
      `  <img src="https://img.shields.io/badge/status-${version.replaceAll("-", "--")}-orange?style=for-the-badge" />`,
      `> **Early development (\`${version}\`). Images first.**`,
    ],
    "PRODUCT.md": [`Early product (\`${version}\`): images first.`],
  }
  return Object.fromEntries(
    Object.entries(files).map(([k, lines]) => [k, lines.join(eol) + eol])
  )
}

/** An in-memory file system over `files`. */
function memoryFs(files) {
  const store = { ...files }
  return {
    store,
    readFile: (f) => {
      if (!(f in store)) throw new Error(`no ${f}`)
      return store[f]
    },
    writeFile: (f, text) => {
      store[f] = text
    },
  }
}

describe("parseSemver", () => {
  it("reads a release and a pre-release", () => {
    expect(parseSemver("0.2.2")).toEqual({
      major: 0,
      minor: 2,
      patch: 2,
      prerelease: [],
    })
    expect(parseSemver("1.0.0-rc.3+build.7").prerelease).toEqual(["rc", "3"])
  })

  it("refuses a v prefix, missing parts and leading zeros", () => {
    for (const bad of ["v0.2.2", "0.2", "0.2.2.0", "01.2.3", "0.2.2-", ""]) {
      expect(() => parseSemver(bad), bad).toThrow(/not a SemVer version/)
    }
  })
})

describe("msixVersion", () => {
  it("adds a zero revision to a release", () => {
    expect(msixVersion("0.2.2")).toBe("0.2.2.0")
    expect(msixVersion("0.2.2", { store: true })).toBe("0.2.2.0")
    expect(msixVersion("1.4.0+build.9", { store: true })).toBe("1.4.0.0")
  })

  it("keeps a pre-release out of the Store, whose revision must stay 0", () => {
    expect(() => msixVersion("0.3.0-beta.1", { store: true })).toThrow(
      /pre-release.*must be a release version/s
    )
  })

  it("packs a pre-release for sideload with its trailing number as the revision", () => {
    expect(msixVersion("0.3.0-beta.1")).toBe("0.3.0.1")
    expect(msixVersion("0.3.0-rc.12")).toBe("0.3.0.12")
    expect(msixVersion("0.3.0-4")).toBe("0.3.0.4")
  })

  it("refuses a pre-release it can't number", () => {
    for (const bad of ["0.3.0-beta", "0.3.0-beta.0", "0.3.0-beta.65536"]) {
      expect(() => msixVersion(bad), bad).toThrow(/must end in a number/)
    }
  })

  it("refuses a part above 65535", () => {
    expect(() => msixVersion("0.65536.0")).toThrow(/minor number 65536/)
  })
})

describe("bumpVersion", () => {
  it.each([
    ["LF", "\n"],
    ["CRLF", "\r\n"],
  ])("writes the version into every site (%s)", (_, eol) => {
    const fs = memoryFs(fixtureFiles("0.2.2", eol))
    const changed = bumpVersion("0.3.0-beta.1", fs.readFile, fs.writeFile)
    expect(changed.sort()).toEqual(
      [...new Set(VERSION_SITES.map((s) => s.file))].sort()
    )
    expect(fs.store).toEqual(fixtureFiles("0.3.0-beta.1", eol))
    expect(currentVersion(fs.readFile)).toBe("0.3.0-beta.1")
  })

  it("keeps release:check passing through an RC and its release (what the back-merge brings dev)", () => {
    const fs = memoryFs(fixtureFiles("0.2.2"))
    for (const version of ["0.3.0-rc.1", "0.3.0-rc.2", "0.3.0"]) {
      bumpVersion(version, fs.readFile, fs.writeFile)
      expect(currentVersion(fs.readFile)).toBe(version)
    }
    expect(fs.store).toEqual(fixtureFiles("0.3.0"))
  })

  it("leaves other crates and nested versions alone", () => {
    const fs = memoryFs(fixtureFiles())
    bumpVersion("0.3.0", fs.readFile, fs.writeFile)
    expect(fs.store["backend/Cargo.lock"]).toContain(
      'name = "crypto-common"\nversion = "0.2.2"'
    )
    expect(fs.store["backend/Cargo.toml"]).toContain(
      'serde = { version = "1.0" }'
    )
    expect(fs.store["backend/tauri.conf.json"]).toContain('"version": "9.9.9"')
  })

  it("writes nothing when the version is invalid or a site is missing", () => {
    const fs = memoryFs(fixtureFiles())
    const before = { ...fs.store }
    expect(() => bumpVersion("v0.3.0", fs.readFile, fs.writeFile)).toThrow()
    expect(() => bumpVersion("0.3.0-beta", fs.readFile, fs.writeFile)).toThrow()
    fs.store["PRODUCT.md"] = "No version here.\n"
    expect(() => bumpVersion("0.3.0", fs.readFile, fs.writeFile)).toThrow(
      /PRODUCT\.md: could not find the early product note/
    )
    expect({ ...fs.store, "PRODUCT.md": before["PRODUCT.md"] }).toEqual(before)
  })
})

describe("currentVersion", () => {
  it("names every site that disagrees", () => {
    const fs = memoryFs(fixtureFiles("0.2.2"))
    fs.store["frontend/lib/legal.ts"] =
      fixtureFiles("0.2.1")["frontend/lib/legal.ts"]
    expect(() => currentVersion(fs.readFile)).toThrow(
      /frontend\/lib\/legal\.ts \(APP_VERSION_FALLBACK\): 0\.2\.1/
    )
  })
})

describe("this repo", () => {
  const readRepoFile = (f) => readFileSync(join(REPO_ROOT, f), "utf8")

  it("has every version site, all holding the same version", () => {
    for (const site of readVersions(readRepoFile)) {
      expect(site.version, `${site.file} (${site.label})`).not.toBeNull()
    }
    expect(() => currentVersion(readRepoFile)).not.toThrow()
  })

  it("keeps the MSIX template free of a real version (pack.ps1 writes it)", () => {
    const manifest = readRepoFile("packaging/msix/Package.appxmanifest")
    expect(manifest).toMatch(/Version="0\.0\.0\.0"/)
  })
})
