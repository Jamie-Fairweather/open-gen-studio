/**
 * The Blueprint tables in the docs list exactly the Official Blueprints that ship, with the
 * facts their manifests give. Adding, retiring or re-licensing a Blueprint without fixing
 * the tables fails here.
 */
import { readdirSync, readFileSync } from "node:fs"
import { join, resolve } from "node:path"
import { describe, expect, it } from "vitest"

const REPO_ROOT = resolve(import.meta.dirname, "..")
const BLUEPRINTS_DIR = join(REPO_ROOT, "content", "blueprints")

/** Every shipped Official manifest (folders starting with `_` are examples). */
function shippedManifests() {
  return readdirSync(BLUEPRINTS_DIR, { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && !entry.name.startsWith("_"))
    .map((entry) =>
      JSON.parse(
        readFileSync(join(BLUEPRINTS_DIR, entry.name, "manifest.json"), "utf8")
      )
    )
}

/**
 * The body rows of the first Markdown table after `heading`, as trimmed cell texts with
 * backticks dropped.
 * @param {string} markdown
 * @param {string} heading A whole heading line, e.g. `## Official Blueprints`.
 * @returns {string[][]}
 */
function tableAfter(markdown, heading) {
  const lines = markdown.split(/\r?\n/)
  const start = lines.indexOf(heading)
  if (start < 0) throw new Error(`heading not found: ${heading}`)
  const rows = []
  for (const line of lines.slice(start + 1)) {
    if (!line.startsWith("|")) {
      if (rows.length > 0) break
      continue
    }
    rows.push(
      line
        .slice(1, -1)
        .split("|")
        .map((cell) => cell.trim().replaceAll("`", ""))
    )
  }
  // Drop the header row and the |---| separator.
  return rows.slice(2)
}

describe("tableAfter", () => {
  it("reads the body rows of the table under a heading", () => {
    const text = [
      "## Other",
      "| x |",
      "## Packs",
      "Intro.",
      "",
      "| Id | `arch` |",
      "| -- | ------ |",
      "| `a` | `z` |",
      "| b | y |",
      "",
      "| later | table |",
    ].join("\n")
    expect(tableAfter(text, "## Packs")).toEqual([
      ["a", "z"],
      ["b", "y"],
    ])
  })
})

describe("README Official Blueprints table", () => {
  const rows = tableAfter(
    readFileSync(join(REPO_ROOT, "README.md"), "utf8"),
    "## Official Blueprints"
  )
  const byName = new Map(rows.map((row) => [row[0], row]))
  const manifests = shippedManifests()

  it("lists every shipped Blueprint once, by its name", () => {
    expect(rows.map((row) => row[0]).sort()).toEqual(
      manifests.map((m) => m.name).sort()
    )
  })

  it.each(manifests.map((m) => [m.name, m]))(
    "%s: VRAM, Hugging Face account and license match its manifest",
    (name, manifest) => {
      const [, , vram, account, license] = byName.get(name)
      expect(vram).toBe(`${manifest.minimumVramGb} GB`)
      const gated = manifest.models.some((model) => model.acceptance)
      expect(account).toBe(gated ? "Yes" : "No")
      // The cell starts with the license's name, maybe without its version.
      const licenseName = license.split(":")[0]
      expect(manifest.license.name.startsWith(licenseName)).toBe(true)
    }
  )
})

describe("content/blueprints/README.md Packs today table", () => {
  const rows = tableAfter(
    readFileSync(join(BLUEPRINTS_DIR, "README.md"), "utf8"),
    "### Packs today"
  )

  it("lists every shipped Blueprint id with its arch", () => {
    const listed = rows.map(([id, arch]) => [id, arch])
    const shipped = shippedManifests().map((m) => [m.id, m.arch])
    const byId = (a, b) => a[0].localeCompare(b[0])
    expect(listed.sort(byId)).toEqual(shipped.sort(byId))
  })
})
