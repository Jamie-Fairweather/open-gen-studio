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
