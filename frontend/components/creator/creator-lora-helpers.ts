import { RECIPE_ARCHES } from "@/lib/arch"

/**
 * One architecture row in a LoRA pack: arch id, download URL, and the trigger words for
 * that arch's file as typed (comma-separated; empty means the pack's words apply).
 */
export type VariantRow = {
  key: string
  arch: string
  url: string
  triggerWords: string
}

/** Trigger words typed as a comma-separated list: trimmed, blanks and repeats dropped. */
export function parseTriggerWords(text: string): string[] {
  const words = text
    .split(",")
    .map((w) => w.trim())
    .filter(Boolean)
  return [...new Set(words)]
}

/** Saved trigger words as the form shows them. */
export function formatTriggerWords(words: readonly string[]): string {
  return words.join(", ")
}

/**
 * Trigger words to save from the typed `text`. When the text is exactly how `saved` was
 * shown, `saved` comes back as it was (even a word holding a comma); otherwise the text
 * is parsed.
 */
export function triggerWordsForSave(
  text: string,
  saved: readonly string[] | null | undefined
): string[] {
  if (saved != null && text === formatTriggerWords(saved)) return [...saved]
  return parseTriggerWords(text)
}

/** Fresh variant row with a unique key; defaults to the first recipe arch. */
export function newRow(partial?: Partial<VariantRow>): VariantRow {
  return {
    key: crypto.randomUUID(),
    arch: partial?.arch ?? RECIPE_ARCHES[0] ?? "krea2",
    url: partial?.url ?? "",
    triggerWords: partial?.triggerWords ?? "",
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

/** One arch CivitAI offers for a model page: its download link and trigger words. */
export type OfferedVariant = {
  arch: string
  url: string
  /** The version's own trigger words on CivitAI. */
  triggerWords?: readonly string[]
}

/**
 * Put the per-arch download URLs from expanding the model page in row `sourceKey` into
 * the rows, filling only empty ones: a row that already has a URL (a pinned version or a
 * hand-typed link) is never replaced. The source row's page link counts as empty, since
 * it is what was expanded. An arch without a row takes a blank row CivitAI has nothing
 * for, else a new row. A filled row also takes that version's trigger words, unless it
 * already has words typed. When nothing could be filled, the rows come back unchanged.
 */
export function fillVariantRows(
  rows: VariantRow[],
  sourceKey: string,
  variants: readonly OfferedVariant[]
): FilledRows {
  const next = rows.map((r) => (r.key === sourceKey ? { ...r, url: "" } : r))
  const offered = new Set(variants.map((v) => v.arch))
  const filled: string[] = []
  const kept: string[] = []
  const isEmpty = (r: VariantRow) => !r.url.trim()
  /** `row` filled with `v`: its link, and its words when the row has none typed. */
  const fill = (row: VariantRow, v: OfferedVariant): VariantRow => ({
    ...row,
    arch: v.arch,
    url: v.url,
    triggerWords: row.triggerWords.trim()
      ? row.triggerWords
      : formatTriggerWords(v.triggerWords ?? []),
  })
  for (const v of variants) {
    const index = next.findIndex((r) => r.arch === v.arch)
    if (index >= 0) {
      if (isEmpty(next[index])) {
        next[index] = fill(next[index], v)
        filled.push(v.arch)
      } else {
        kept.push(v.arch)
      }
      continue
    }
    const free = next.findIndex((r) => isEmpty(r) && !offered.has(r.arch))
    if (free >= 0) {
      next[free] = fill(next[free], v)
    } else {
      next.push(fill(newRow(), v))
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
