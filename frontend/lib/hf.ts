/** Hugging Face gated model repo page (license acceptance). */
export type GatedModelRepo = {
  /** Repo id, e.g. `black-forest-labs/FLUX.1-dev`. */
  id: string
  /** Model page URL where the user accepts the license. */
  pageUrl: string
}

/** One half of a Hugging Face repo id (the org or the repo name). */
const REPO_ID_PART = /^[A-Za-z0-9][A-Za-z0-9._-]*$/

/**
 * Extract `org/repo` page URL from an HF resolve/blob URL.
 *
 * The URL comes from a manifest, so only real repo-id characters are kept: a path
 * like `/a&calc&/b/…` gives `null`, never a page link carrying `&` or `%`.
 */
export function hfRepoFromModelUrl(url: string): GatedModelRepo | null {
  const trimmed = url.trim()
  if (!trimmed) return null
  try {
    const parsed = new URL(trimmed)
    const host = parsed.hostname.toLowerCase()
    if (host !== "huggingface.co" && host !== "hf.co") return null
    const parts = parsed.pathname.split("/").filter(Boolean)
    if (parts.length < 2) return null
    if (!REPO_ID_PART.test(parts[0]) || !REPO_ID_PART.test(parts[1])) {
      return null
    }
    const id = `${parts[0]}/${parts[1]}`
    return { id, pageUrl: `https://huggingface.co/${id}` }
  } catch {
    return null
  }
}
