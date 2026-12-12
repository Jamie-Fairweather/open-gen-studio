/** CivitAI's front doors. */
const CIVITAI_HOSTS = ["civitai.com", "civitai.red"]

/**
 * True for CivitAI URLs: the parsed host is `civitai.com` / `civitai.red` or a subdomain
 * (`image.civitai.com`). Only the host counts, never text elsewhere in the URL, so
 * `https://civitai.com.evil.example/` and `https://evil.example/?x=civitai.com` are not
 * CivitAI. A URL that does not parse is not CivitAI.
 */
export function isCivitaiUrl(url: string): boolean {
  let host: string
  try {
    host = new URL(url.trim()).hostname.toLowerCase()
  } catch {
    return false
  }
  return CIVITAI_HOSTS.some((h) => host === h || host.endsWith(`.${h}`))
}
