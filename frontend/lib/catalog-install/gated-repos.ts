import { hfRepoFromModelUrl } from "@/lib/hf"
import type { GatedRepo } from "./types"

type GatedModel = {
  gated?: boolean
  url?: string | null
}

type BlueprintModels = {
  models?: GatedModel[] | null
}

/**
 * The HF repos of gated file links `urls`, deduped, each with its first file URL (to check
 * access with). Links that aren't Hugging Face files are left out.
 */
export function gatedReposFromUrls(urls: readonly string[]): GatedRepo[] {
  const byId = new Map<string, GatedRepo>()
  for (const fileUrl of urls) {
    const repo = hfRepoFromModelUrl(fileUrl)
    if (repo && !byId.has(repo.id)) byId.set(repo.id, { ...repo, fileUrl })
  }
  return [...byId.values()]
}

/**
 * Deduped HF repos from a blueprint's gated models, each with one of its file URLs (to
 * check access with); empty on detail-load failure.
 */
export async function collectGatedRepos(
  id: string,
  getBlueprint: (id: string) => Promise<BlueprintModels>
): Promise<GatedRepo[]> {
  try {
    const detail = await getBlueprint(id)
    return gatedReposFromUrls(
      (detail.models ?? [])
        .filter((model) => model.gated)
        .map((model) => model.url ?? "")
    )
  } catch {
    return []
  }
}
