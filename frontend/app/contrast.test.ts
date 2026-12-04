import { readFileSync, readdirSync, statSync } from "node:fs"
import { join, relative } from "node:path"
import { describe, expect, it } from "vitest"

/** WCAG AA minimum for normal-size text. */
const AA = 4.5
/** Lowest opacity muted text may use: `text-muted-foreground/80`. */
const MIN_MUTED_PERCENT = 80

const root = process.cwd()
const read = (file: string) => readFileSync(join(root, file), "utf8")

type Rgb = [number, number, number]

/** Custom properties declared in one top-level CSS block (e.g. `.dark`). */
function block(css: string, selector: string): Record<string, string> {
  const start = css.indexOf(`\n${selector} {`)
  expect(start, selector).toBeGreaterThanOrEqual(0)
  const body = css.slice(start, css.indexOf("\n}", start))
  const vars: Record<string, string> = {}
  for (const [, name, value] of body.matchAll(/--([a-z0-9-]+):\s*([^;]+);/g)) {
    vars[name!] = value!.replace(/\s+/g, " ").trim()
  }
  return vars
}

/** Tailwind's palette (`--color-red-600: oklch(...)`). */
const palette = block(
  read("node_modules/tailwindcss/theme.css").replace(/^/, "\n"),
  "@theme default"
)

/** oklch(L% C H) → sRGB 0-255 (CSS Color 4 matrices). */
function oklch(l: number, c: number, h: number): Rgb {
  const a = c * Math.cos((h * Math.PI) / 180)
  const b = c * Math.sin((h * Math.PI) / 180)
  const L = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3
  const M = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3
  const S = (l - 0.0894841775 * a - 1.291485548 * b) ** 3
  const linear = [
    4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S,
    -1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S,
    -0.0041960863 * L - 0.7034186147 * M + 1.707614701 * S,
  ]
  return linear.map((x) => {
    const v = Math.min(1, Math.max(0, x))
    return 255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055)
  }) as Rgb
}

/** A token value that is a hex color or a `var(--color-*)` from the palette. */
function color(value: string): Rgb {
  const hex = value.match(/^#([0-9a-f]{6})$/i)
  if (hex)
    return [0, 2, 4].map((i) => parseInt(hex[1]!.slice(i, i + 2), 16)) as Rgb
  const ref = value.match(/^var\(--color-([a-z0-9-]+)\)$/)
  if (ref) return color(palette[`color-${ref[1]}`]!)
  const ok = value.match(/^oklch\(([\d.]+)% ([\d.]+) ([\d.]+)\)$/)
  if (ok) return oklch(Number(ok[1]) / 100, Number(ok[2]), Number(ok[3]))
  throw new Error(`Unsupported color in test: ${value}`)
}

/** `fg` at `alpha` painted over `bg`. */
function over(fg: Rgb, bg: Rgb, alpha: number): Rgb {
  return fg.map((v, i) => v * alpha + bg[i]! * (1 - alpha)) as Rgb
}

/** WCAG 2 contrast ratio. */
function contrast(a: Rgb, b: Rgb): number {
  const lum = (c: Rgb) => {
    const [r, g, bl] = c.map((v) => {
      const s = v / 255
      return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
    })
    return 0.2126 * r! + 0.7152 * g! + 0.0722 * bl!
  }
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x)
  return (hi! + 0.05) / (lo! + 0.05)
}

/** Every non-test `.tsx` file under `dir`. */
function sources(dir: string): string[] {
  return readdirSync(join(root, dir)).flatMap((name) => {
    const path = join(dir, name)
    if (statSync(join(root, path)).isDirectory()) return sources(path)
    return name.endsWith(".tsx") && !name.includes(".test.") ? [path] : []
  })
}

// The app always runs the dark theme (`<html class="dark">`).
const dark = block(read("frontend/app/globals.css"), ".dark")
const WHITE: Rgb = [255, 255, 255]
const SURFACES = ["background", "card", "popover", "muted"] as const

describe("text contrast (WCAG AA, dark theme)", () => {
  it(`keeps muted text at ${MIN_MUTED_PERCENT}% readable on every surface`, () => {
    const muted = color(dark["muted-foreground"]!)
    for (const surface of SURFACES) {
      const bg = color(dark[surface]!)
      const ratio = contrast(over(muted, bg, MIN_MUTED_PERCENT / 100), bg)
      expect(
        ratio,
        `muted/${MIN_MUTED_PERCENT} on ${surface}`
      ).toBeGreaterThanOrEqual(AA)
    }
  })

  it("never fades muted text below that floor", () => {
    const offenders: string[] = []
    for (const file of [
      ...sources("frontend/components"),
      ...sources("frontend/app"),
    ]) {
      for (const [match, percent] of read(file).matchAll(
        /\btext-muted-foreground\/(\d+)\b/g
      )) {
        if (Number(percent) < MIN_MUTED_PERCENT) {
          offenders.push(`${relative(root, join(root, file))}: ${match}`)
        }
      }
    }
    expect(offenders).toEqual([])
  })

  it("puts white text on a destructive fill dark enough to read, hovered or not", () => {
    const fill = color(dark["destructive-solid"]!)
    expect(contrast(WHITE, fill)).toBeGreaterThanOrEqual(AA)
    // Hover is the fill at 90% over the surface behind the button.
    for (const surface of SURFACES) {
      const hovered = over(fill, color(dark[surface]!), 0.9)
      expect(contrast(WHITE, hovered), surface).toBeGreaterThanOrEqual(AA)
    }
  })

  it("fills destructive buttons and badges with that solid red, not the text red", () => {
    for (const file of [
      "frontend/components/ui/button.tsx",
      "frontend/components/ui/badge.tsx",
    ]) {
      const src = read(file)
      expect(src, file).toContain("bg-destructive-solid text-white")
      expect(src, file).not.toMatch(/\bbg-destructive text-white\b/)
    }
  })
})
