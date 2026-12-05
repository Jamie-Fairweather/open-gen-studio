import { hfRepoFromModelUrl } from "@/lib/hf"
import type { AcceptanceGate } from "@/lib/host"
import type { GatedRepo } from "./types"

type GatedModel = {
  gated?: boolean
  url?: string | null
  acceptance?: AcceptanceGate | null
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
 * The maker repos of license gates `gates`, deduped, each checked with its gate's check
 * file (which may sit in another repo than the file that downloads, for a mirror).
 */
export function gatedReposFromAcceptance(
  gates: readonly AcceptanceGate[]
): GatedRepo[] {
  const byId = new Map<string, GatedRepo>()
  for (const gate of gates) {
    if (!byId.has(gate.repo)) {
      byId.set(gate.repo, {
        id: gate.repo,
        pageUrl: gate.pageUrl,
        fileUrl: gate.checkUrl,
      })
    }
  }
  return [...byId.values()]
}

/**
 * Deduped HF repos from a blueprint's gated models, each with one of its file URLs (to
 * check access with); empty on detail-load failure.
 *
 * A model whose license an Official manifest says must be accepted (`acceptance`) names
 * the maker's repo, page and check file, even when the file itself comes from an open
 * mirror (Krea 2 on Comfy-Org): the license is accepted, and checked, there.
 */
export async function collectGatedRepos(
  id: string,
  getBlueprint: (id: string) => Promise<BlueprintModels>
): Promise<GatedRepo[]> {
  let models: GatedModel[]
  try {
    models = (await getBlueprint(id)).models ?? []
  } catch {
    return []
  }
  const byId = new Map<string, GatedRepo>(
    gatedReposFromAcceptance(
      models.flatMap((model) => (model.acceptance ? [model.acceptance] : []))
    ).map((repo) => [repo.id, repo])
  )
  const fromUrls = gatedReposFromUrls(
    models
      .filter((model) => model.gated && !model.acceptance)
      .map((model) => model.url ?? "")
  )
  for (const repo of fromUrls) {
    if (!byId.has(repo.id)) byId.set(repo.id, repo)
  }
  return [...byId.values()]
}
