import type { SettingKey } from "@/lib/host"

/** Setting that remembers which gated Hugging Face repos the user said they accepted. */
export const SETTING_HF_TERMS_ACCEPTED =
  "hf_gated_terms_accepted" satisfies SettingKey

/** Repo ids from the saved setting; anything unreadable counts as none. */
export function parseAcceptedRepos(raw: string | null | undefined): string[] {
  if (!raw) return []
  try {
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return []
    return [
      ...new Set(parsed.filter((id): id is string => typeof id === "string")),
    ]
  } catch {
    return []
  }
}

/** `current` plus `ids`, without duplicates (the same array back when nothing is new). */
export function withAcceptedRepos(
  current: readonly string[],
  ids: readonly string[]
): readonly string[] {
  const added = [...new Set(ids)].filter((id) => !current.includes(id))
  return added.length === 0 ? current : [...current, ...added]
}

/** `current` without `ids` (the same array back when none of them were there). */
export function withoutAcceptedRepos(
  current: readonly string[],
  ids: readonly string[]
): readonly string[] {
  return current.some((id) => ids.includes(id))
    ? current.filter((id) => !ids.includes(id))
    : current
}
