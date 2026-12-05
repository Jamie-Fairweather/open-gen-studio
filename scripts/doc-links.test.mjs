import { join, resolve } from "node:path"
import { describe, expect, it } from "vitest"
import {
  brokenLinks,
  isSnapshotDoc,
  linkPath,
  relativeLinks,
  trackedDocs,
} from "./doc-links.mjs"

const REPO_ROOT = resolve(import.meta.dirname, "..")

describe("relativeLinks", () => {
  it("finds inline links, images and reference definitions", () => {
    const text = [
      "See [the plan](./PLAN.md).",
      '![titled](img/b.png "Title")',
      "[ref]: ../README.md",
    ].join("\n")
    expect(relativeLinks(text)).toEqual([
      { line: 1, target: "./PLAN.md" },
      { line: 2, target: "img/b.png" },
      { line: 3, target: "../README.md" },
    ])
  })

  it("skips web links, mail links and same-page anchors", () => {
    const text =
      "[a](https://x.dev) [b](mailto:me@x.dev) [c](#usage) [d](./ok.md#usage)"
    expect(relativeLinks(text)).toEqual([{ line: 1, target: "./ok.md#usage" }])
  })

  it("skips links inside code", () => {
    const text = [
      "Inline `[not](a-link.md)` code.",
      "```md",
      "[also not](a-link.md)",
      "```",
      "~~~",
      "[nor](this.md)",
      "~~~",
      "[real](real.md)",
    ].join("\n")
    expect(relativeLinks(text)).toEqual([{ line: 8, target: "real.md" }])
  })
})

describe("linkPath", () => {
  it("resolves from the linking file and drops anchors and queries", () => {
    const root = resolve("/repo")
    expect(linkPath(root, "docs/contributing/x.md", "../../lib/a.ts#L3")).toBe(
      join(root, "lib", "a.ts")
    )
    expect(linkPath(root, "docs/x.md", "/README.md?plain=1")).toBe(
      join(root, "README.md")
    )
    expect(linkPath(root, "docs/x.md", "my%20file.md")).toBe(
      join(root, "docs", "my file.md")
    )
  })
})

describe("brokenLinks", () => {
  it("reports each missing target with its file and line", () => {
    const root = resolve("/repo")
    const docs = {
      [join(root, "docs", "a.md")]: "[ok](../README.md)\n[gone](../lib/x.ts)",
    }
    const present = new Set([join(root, "README.md")])
    expect(
      brokenLinks(
        root,
        ["docs/a.md"],
        (p) => present.has(p),
        (p) => docs[p]
      )
    ).toEqual([{ file: "docs/a.md", line: 2, target: "../lib/x.ts" }])
  })
})

describe("isSnapshotDoc", () => {
  it("skips dated audits but still checks their index", () => {
    expect(isSnapshotDoc("docs/audit/2026-12-03-full-audit.md")).toBe(true)
    expect(isSnapshotDoc("docs/audit/README.md")).toBe(false)
    expect(isSnapshotDoc("docs/ROADMAP.md")).toBe(false)
  })
})

describe("repo docs", () => {
  it("only link to files that exist", () => {
    const files = trackedDocs(REPO_ROOT)
    expect(files).toContain("README.md")
    expect(files.filter((f) => f.startsWith("docs/audit/"))).toEqual([
      "docs/audit/README.md",
    ])
    expect(brokenLinks(REPO_ROOT, files)).toEqual([])
  })
})
