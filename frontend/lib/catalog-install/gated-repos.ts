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
 * Deduped HF repos from a blueprint's gated models, each with one of its file URLs (to
 * check access with); empty on detail-load failure.
 */
export async function collectGatedRepos(
  id: string,
  getBlueprint: (id: string) => Promise<BlueprintModels>
): Promise<GatedRepo[]> {
  try {
    const detail = await getBlueprint(id)
    const byId = new Map<string, GatedRepo>()
    for (const model of detail.models ?? []) {
      if (!model.gated) continue
      const fileUrl = model.url ?? ""
      const repo = hfRepoFromModelUrl(fileUrl)
      if (repo && !byId.has(repo.id)) byId.set(repo.id, { ...repo, fileUrl })
    }
    return [...byId.values()]
  } catch {
    return []
  }
}
