import { isCivitaiUrl } from "@/lib/civitai"

/**
 * True for a bare CivitAI model page (`civitai.com/models/<id>/…` with no
 * `modelVersionId`). Only these mean "whatever is newest": a version link or a
 * download link already names one file, so it must never be expanded or re-pinned.
 */
export function isCivitaiModelPage(url: string): boolean {
  let parsed: URL
  try {
    parsed = new URL(url.trim())
  } catch {
    return false
  }
  if (!isCivitaiUrl(url) || parsed.searchParams.has("modelVersionId")) {
    return false
  }
  const [first, id] = parsed.pathname.split("/").filter(Boolean)
  return first === "models" && /^\d+$/.test(id ?? "")
}
