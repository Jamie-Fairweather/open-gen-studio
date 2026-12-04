import { readdirSync, readFileSync } from "node:fs"
import { join, relative } from "node:path"
import { describe, expect, it } from "vitest"

/**
 * DESIGN.md rules that drift one class at a time: text sizes come from the type scale,
 * colours from the theme tokens, and lime never glows. These read the source and list
 * every line that breaks one. `components/ui` (the coss primitives) is left out: it
 * follows coss, not these rules.
 */
const ROOT = join(process.cwd(), "frontend")

/** App source files (not tests, generated code or coss primitives), as [path, lines]. */
function sources(): [string, string[]][] {
  const out: [string, string[]][] = []
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name)
      const file = relative(process.cwd(), path).replaceAll("\\", "/")
      if (entry.isDirectory()) {
        const skip = ["node_modules", ".next", "generated", "test"]
        if (!skip.includes(entry.name) && file !== "frontend/components/ui") {
          walk(path)
        }
      } else if (/\.tsx?$/.test(entry.name) && !/\.test\./.test(entry.name)) {
        out.push([file, readFileSync(path, "utf8").split(/\r?\n/)])
      }
    }
  }
  walk(ROOT)
  return out
}

/** Class-like tokens on a line (split on whitespace and quotes). */
const tokens = (line: string) => line.split(/[\s"'`]+/).filter(Boolean)

/** `file:line  text` for each line where `test` holds. */
function offending(test: (line: string) => boolean): string[] {
  return sources().flatMap(([file, lines]) =>
    lines.flatMap((line, i) =>
      test(line) ? [`${file}:${i + 1}  ${line.trim()}`] : []
    )
  )
}

/** The one colour outside the tokens: the Windows red behind the titlebar's Close. */
const WINDOWS_CLOSE = "hover:bg-[#e81123] hover:text-white"

describe("type scale", () => {
  it("uses named text sizes, not one-off pixel or rem values", () => {
    // `text-2xs` (11px) and `text-3xs` (10px) live in globals.css.
    expect(
      offending((line) => tokens(line).some((t) => /(^|:)text-\[\.?\d/.test(t)))
    ).toEqual([])
  })

  it("uses named letter-spacing, not one-off values", () => {
    expect(
      offending((line) => tokens(line).some((t) => /(^|:)tracking-\[/.test(t)))
    ).toEqual([])
  })

  it("tracks small uppercase text with the label spacing", () => {
    expect(
      offending((line) => {
        const t = tokens(line)
        return (
          t.includes("uppercase") &&
          t.some((c) => c === "text-2xs" || c === "text-3xs") &&
          !t.includes("tracking-label")
        )
      })
    ).toEqual([])
  })
})

describe("theme tokens", () => {
  it("takes colours from the tokens, not Tailwind's palette", () => {
    const palette =
      /(^|:)(bg|text|border|from|via|to|ring|fill|stroke|shadow|outline|divide|decoration|caret)-(white|black|zinc|neutral|gray|slate|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)([-/]|$)/
    expect(
      offending(
        (line) =>
          !line.includes(WINDOWS_CLOSE) &&
          tokens(line).some((t) => palette.test(t))
      )
    ).toEqual([])
  })

  it("has no hard-coded hex or rgb colours in classes", () => {
    const literal = /\[[^\]]*(#[0-9a-f]{3,8}(?![0-9a-f])|rgba?\()/i
    expect(
      offending(
        (line) =>
          !line.includes(WINDOWS_CLOSE) &&
          tokens(line).some((t) => literal.test(t))
      )
    ).toEqual([])
  })

  it("paints the native window in the page background, so opening doesn't flash", () => {
    const css = readFileSync(join(ROOT, "app/globals.css"), "utf8")
    const dark = css.slice(css.indexOf("\n.dark {"))
    const background = dark.match(/--background:\s*(#[0-9a-f]{6});/i)?.[1]
    const conf = JSON.parse(
      readFileSync(join(process.cwd(), "backend/tauri.conf.json"), "utf8")
    ) as { app: { windows: { backgroundColor?: string }[] } }
    expect(background).toBeDefined()
    for (const window of conf.app.windows) {
      expect(window.backgroundColor?.toLowerCase()).toBe(
        background!.toLowerCase()
      )
    }
  })
})

describe("acid lime", () => {
  it("never glows", () => {
    // DESIGN.md: no neon glow stacks. Lime marks actions, selection and live status.
    expect(
      offending((line) =>
        tokens(line).some((t) => /(^|:)shadow-primary/.test(t))
      )
    ).toEqual([])
  })
})
