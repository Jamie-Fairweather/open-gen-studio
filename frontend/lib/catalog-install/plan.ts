import type { HfAccess } from "@/lib/host"
import type {
  PlanCatalogInstallInput,
  PlanCatalogInstallResult,
  TokenStatus,
} from "./types"

/** True for Civitai CDN / page URLs (token gate uses this). */
export function isCivitaiUrl(url: string): boolean {
  const lower = url.toLowerCase()
  return lower.includes("civitai.com") || lower.includes("civitai.red")
}

/**
 * Which providers the app has a token for. A token in the environment counts: downloads
 * use `HF_TOKEN` / `CIVITAI_API_KEY` whenever nothing is saved.
 */
export function tokenStatusFrom(status: {
  huggingface: boolean
  civitai: boolean
  huggingfaceEnvVar: string | null
  civitaiEnvVar: string | null
}): TokenStatus {
  return {
    huggingface: status.huggingface || status.huggingfaceEnvVar != null,
    civitai: status.civitai || status.civitaiEnvVar != null,
  }
}

/**
 * Decide proceed vs token/terms gate before starting a Catalog download. The gates always
 * run in the same order (HF token, CivitAI key, gated terms), so running the plan again
 * after any confirm finds whatever is still missing.
 */
export async function planCatalogInstall(
  input: PlanCatalogInstallInput
): Promise<PlanCatalogInstallResult> {
  if (input.tokensAlreadyDecided) return { action: "proceed" }

  const { row, tokens } = input

  if (row.kind === "lora") {
    if (isCivitaiUrl(input.loraUrl ?? "") && !tokens.civitai) {
      return { action: "gate", need: { type: "civitai-token" } }
    }
    return { action: "proceed" }
  }

  if (row.kind !== "blueprint") return { action: "proceed" }

  const blueprint = input.blueprint
  if (blueprint?.requiresHfToken && !tokens.huggingface) {
    return { action: "gate", need: { type: "hf-token" } }
  }
  if (blueprint?.requiresCivitaiToken && !tokens.civitai) {
    return { action: "gate", need: { type: "civitai-token" } }
  }
  if (!blueprint?.requiresHfToken) return { action: "proceed" }

  const repos = input.collectGatedRepos
    ? await input.collectGatedRepos(row.id)
    : []
  // Nothing identifiable to accept: the download itself reports what went wrong.
  if (repos.length === 0) return { action: "proceed" }
  const access: HfAccess[] = input.checkGatedAccess
    ? await input.checkGatedAccess(repos)
    : repos.map(() => "unknown")
  if (access.includes("tokenRejected")) {
    return { action: "gate", need: { type: "hf-token", rejected: true } }
  }
  if (access.includes("noToken")) {
    return { action: "gate", need: { type: "hf-token" } }
  }
  const accepted = input.acceptedRepos ?? []
  const blocked = repos.filter((repo, i) => {
    const answer = access[i] ?? "unknown"
    if (answer === "termsNotAccepted") return true
    return answer === "unknown" && !accepted.includes(repo.id)
  })
  if (blocked.length > 0) {
    return { action: "gate", need: { type: "gated-terms", repos: blocked } }
  }
  return { action: "proceed" }
}
