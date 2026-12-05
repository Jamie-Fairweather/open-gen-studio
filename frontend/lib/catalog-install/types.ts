import type { GatedModelRepo } from "@/lib/hf"
import type {
  AcceptanceGate,
  DownloadSpec,
  EnsureOpts,
  EnsureResult,
  HfAccess,
} from "@/lib/host"

/**
 * A Catalog row the install module can start: the same typed `DownloadSpec` the host
 * queues and reports on every download job, so a job's row is just `job.spec`.
 */
export type CatalogRow = DownloadSpec

/**
 * A Catalog row that can wait behind a token or gated-terms dialog. Only one waits at a
 * time: every gate replaces it and every cancel clears it.
 */
export type PendingInstall = Extract<
  CatalogRow,
  { kind: "blueprint" } | { kind: "lora" } | { kind: "control-model" }
>

/**
 * A Catalog row whose files can come from gated Hugging Face repos, so its install asks
 * for a token and the repos' terms first: a Blueprint, or a ControlNet or style reference
 * model.
 */
export type HfGatedInstall = Extract<
  PendingInstall,
  { kind: "blueprint" } | { kind: "control-model" }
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

/** What a ControlNet or style reference model's install must ask for first. */
export type ControlModelGate = {
  /** The maker licenses its files need accepted on Hugging Face; empty when none do. */
  acceptance: readonly AcceptanceGate[]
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
  /** For a `control-model` row: its catalog entry's gated files. */
  controlModel?: ControlModelGate | null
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

/** A download job, as far as telling which Catalog row it installs goes. */
export type SpecJob = {
  spec: DownloadSpec
}

/** Active + queued jobs used to derive installing / queued catalog ids. */
export type DownloadSnapshotLike = {
  active: SpecJob | null
  queued: SpecJob[]
}
