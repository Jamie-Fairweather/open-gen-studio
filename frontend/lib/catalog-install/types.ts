import type { RecipeArch } from "@/lib/arch"
import type { GatedModelRepo } from "@/lib/hf"
import type {
  DownloadSpec,
  EnsureOpts,
  EnsureResult,
  HfAccess,
} from "@/lib/host"

/** A Catalog row the install module can start (or uninstall, where supported). */
export type CatalogRow =
  | { kind: "blueprint"; id: string }
  | { kind: "lora"; id: string; arch: RecipeArch }
  | { kind: "upscale"; id: string }
  | { kind: "promptTools"; provider: string }
  | { kind: "runtime"; engine: string }

/**
 * A Catalog row that can wait behind a token or gated-terms dialog. Only one waits at a
 * time: every gate replaces it and every cancel clears it.
 */
export type PendingInstall = Extract<
  CatalogRow,
  { kind: "blueprint" } | { kind: "lora" }
>

/** A gated Hugging Face repo plus one of its files, used to check access. */
export type GatedRepo = GatedModelRepo & {
  /** A file the Blueprint downloads from this repo. */
  fileUrl: string
}

/** Token / gated-terms dialog the install planner must show first. */
export type GateNeed =
  | {
      type: "hf-token"
      /** Hugging Face refused the token the app has (wrong, expired or revoked). */
      rejected?: boolean
    }
  | { type: "civitai-token" }
  | { type: "gated-terms"; repos: GatedRepo[] }

/** Whether the app has a HF / Civitai token to download with (saved or from the environment). */
export type TokenStatus = {
  huggingface: boolean
  civitai: boolean
}

/** Official Blueprint flags that force a token gate before download. */
export type BlueprintGate = {
  requiresHfToken?: boolean
  requiresCivitaiToken?: boolean
}

/** Catalog row plus token / gated-terms state for `planCatalogInstall`. */
export type PlanCatalogInstallInput = {
  row: CatalogRow
  tokens: TokenStatus
  /**
   * Repo ids the user said they accepted ("I've accepted"). Only trusted when Hugging Face
   * can't be asked; a "not accepted" answer from Hugging Face wins.
   */
  acceptedRepos?: readonly string[]
  /** First-run already collected or skipped tokens. */
  tokensAlreadyDecided?: boolean
  blueprint?: BlueprintGate | null
  loraUrl?: string
  collectGatedRepos?: (id: string) => Promise<GatedRepo[]>
  /** Access for each repo (same order), checked with the token downloads will use. */
  checkGatedAccess?: (repos: GatedRepo[]) => Promise<HfAccess[]>
}

/** Proceed with the download, or open a gate dialog. */
export type PlanCatalogInstallResult =
  { action: "proceed" } | { action: "gate"; need: GateNeed }

/** Host methods `startCatalogInstall` needs (injectable for tests). */
export type CatalogInstallHost = {
  ensureDownload: (
    spec: DownloadSpec,
    opts?: EnsureOpts
  ) => Promise<EnsureResult>
  installRuntime: () => Promise<unknown>
}

/**
 * Store write that opens one gate dialog (closing the others) and stashes the row waiting
 * on it, or closes them all and clears the row.
 */
export type CatalogGatePatch = {
  pendingInstall: PendingInstall | null
  hfTokenDialogOpen: boolean
  civitaiTokenDialogOpen: boolean
  gatedModelDialogOpen: boolean
  gatedModelRepos?: GatedModelRepo[]
}

/** Download-manager row that may carry a catalog `jobKey`. */
export type JobKeyed = {
  jobKey?: string
}

/** Active + queued jobs used to derive installing / queued catalog ids. */
export type DownloadSnapshotLike = {
  active: JobKeyed | null
  queued: JobKeyed[]
}
