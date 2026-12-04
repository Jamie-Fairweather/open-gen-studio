import { readdirSync, readFileSync } from "node:fs"
import { join, relative } from "node:path"
import { describe, expect, it } from "vitest"

/**
 * With "reduce motion" on in the OS, the app should not slide, shake, pulse or zoom.
 * Tailwind's `motion-safe:` / `motion-reduce:` variants do that per class, so these checks
 * read the source and flag motion that runs without one.
 */
const ROOT = join(process.cwd(), "frontend")

/** Every non-test `.tsx` file under `frontend/`, as [repo-relative path, lines]. */
function sources(): [string, string[]][] {
  const out: [string, string[]][] = []
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name)
      if (entry.isDirectory()) {
        if (entry.name !== "node_modules" && entry.name !== ".next") walk(path)
      } else if (entry.name.endsWith(".tsx") && !/\.test\./.test(entry.name)) {
        const file = relative(process.cwd(), path).replaceAll("\\", "/")
        out.push([file, readFileSync(path, "utf8").split(/\r?\n/)])
      }
    }
  }
  walk(ROOT)
  return out
}

/** Class-like tokens on a line (split on whitespace and quotes). */
const tokens = (line: string) => line.split(/[\s"'`]+/).filter(Boolean)

/** `file:line  text` for each line that breaks a rule. */
function offending(test: (line: string) => boolean): string[] {
  return sources().flatMap(([file, lines]) =>
    lines.flatMap((line, i) =>
      test(line) ? [`${file}:${i + 1}  ${line.trim()}`] : []
    )
  )
}

describe("reduced motion", () => {
  it("only zooms or nudges on hover when motion is welcome", () => {
    const hoverMove = /(^|:)(group-)?hover:-?(scale|translate)-/
    expect(
      offending((line) =>
        tokens(line).some(
          (t) => hoverMove.test(t) && !t.startsWith("motion-safe:")
        )
      )
    ).toEqual([])
  })

  it("stops pulses, shakes and shimmers under reduced motion", () => {
    // Spinners stay: they say "working", and stopping one reads as a hang.
    const attention = /^animate-(pulse|bounce|ping|skeleton|toast-[\w-]+)$/
    expect(
      offending(
        (line) =>
          tokens(line).some((t) => attention.test(t)) &&
          !line.includes("motion-reduce:animate-none")
      )
    ).toEqual([])
  })

  it("opens dialogs, popovers and tooltips with a fade alone", () => {
    // The 98% zoom, and the slide-up of a dialog docked to the bottom on a small
    // window, as a popup opens or closes.
    const popupMove = /(^|:)data-(starting|ending)-style:-?(scale|translate)-/
    expect(
      offending((line) =>
        tokens(line).some(
          (t) => popupMove.test(t) && !t.startsWith("motion-safe:")
        )
      )
    ).toEqual([])
  })

  it.each([
    ["frontend/components/shell/side-rail.tsx", "transition-transform"],
    ["frontend/components/shell/side-rail.tsx", "transition-[transform,"],
    ["frontend/components/studio/media-workspace.tsx", "transition-[left,"],
  ])("does not slide the rails: %s %s", (file, marker) => {
    const lines = readFileSync(join(process.cwd(), file), "utf8").split("\n")
    const slide = lines.filter((line) => line.includes(marker))
    expect(slide.length).toBeGreaterThan(0)
    for (const line of slide) expect(line).toContain("motion-reduce:")
  })

  it("fades toasts in place of sliding them", () => {
    const toast = readFileSync(
      join(process.cwd(), "frontend/components/ui/toast.tsx"),
      "utf8"
    )
    expect(toast).toMatch(/motion-reduce:\[transition:opacity[^\]]*\]/)
    expect(toast).not.toMatch(/motion-reduce:\[transition:[^\]]*transform/)
  })
})
