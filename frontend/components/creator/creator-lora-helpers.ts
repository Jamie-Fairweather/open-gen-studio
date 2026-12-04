import { RECIPE_ARCHES } from "@/lib/arch"

/** One architecture row in a LoRA pack: arch id and download URL. */
export type VariantRow = {
  key: string
  arch: string
  url: string
}

/** True for civitai.com or civitai.red URLs (page or download). */
export function looksLikeCivitai(url: string): boolean {
  const u = url.trim().toLowerCase()
  return u.includes("civitai.com") || u.includes("civitai.red")
}

/** Trigger words typed as a comma-separated list: trimmed, blanks and repeats dropped. */
export function parseTriggerWords(text: string): string[] {
  const words = text
    .split(",")
    .map((w) => w.trim())
    .filter(Boolean)
  return [...new Set(words)]
}

/** Fresh variant row with a unique key; defaults to the first recipe arch. */
export function newRow(partial?: Partial<VariantRow>): VariantRow {
  return {
    key: crypto.randomUUID(),
    arch: partial?.arch ?? RECIPE_ARCHES[0] ?? "krea2",
    url: partial?.url ?? "",
  }
}

/** What filling rows from a CivitAI model page did. */
export type FilledRows = {
  rows: VariantRow[]
  /** Arches that got a download URL. */
  filled: string[]
  /** Arches CivitAI offered that already had a URL, which was kept. */
  kept: string[]
}

/**
 * Put the per-arch download URLs from expanding the model page in row `sourceKey` into
 * the rows, filling only empty ones: a row that already has a URL (a pinned version or a
 * hand-typed link) is never replaced. The source row's page link counts as empty, since
 * it is what was expanded. An arch without a row takes a blank row CivitAI has nothing
 * for, else a new row. When nothing could be filled, the rows come back unchanged.
 */
export function fillVariantRows(
  rows: VariantRow[],
  sourceKey: string,
  variants: { arch: string; url: string }[]
): FilledRows {
  const next = rows.map((r) => (r.key === sourceKey ? { ...r, url: "" } : r))
  const offered = new Set(variants.map((v) => v.arch))
  const filled: string[] = []
  const kept: string[] = []
  const isEmpty = (r: VariantRow) => !r.url.trim()
  for (const v of variants) {
    const index = next.findIndex((r) => r.arch === v.arch)
    if (index >= 0) {
      if (isEmpty(next[index])) {
        next[index] = { ...next[index], url: v.url }
        filled.push(v.arch)
      } else {
        kept.push(v.arch)
      }
      continue
    }
    const free = next.findIndex((r) => isEmpty(r) && !offered.has(r.arch))
    if (free >= 0) {
      next[free] = { ...next[free], arch: v.arch, url: v.url }
    } else {
      next.push(newRow({ arch: v.arch, url: v.url }))
    }
    filled.push(v.arch)
  }
  if (filled.length === 0) return { rows, filled, kept }
  // The page link now lives on as per-arch rows; drop its row if nothing landed in it.
  const out = next.filter(
    (r) => r.key !== sourceKey || !isEmpty(r) || next.length === 1
  )
  return { rows: out, filled, kept }
}
