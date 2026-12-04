/** IPC DTOs from Rust (`bun run ipc:types`). Prefer these over importing bindings. */
export type {
  Blueprint,
  BlueprintControl,
  BlueprintDetail,
  BlueprintProbe,
  BlueprintProgress,
  BrokenLoraPack,
  ComfyStatus,
  ComfyUpdateCheck,
  DataDirInfo,
  DataDirProgress,
  DataDirStage,
  DownloadJobView,
  DownloadKind,
  DownloadProgress,
  DownloadProgressStatus,
  DownloadSnapshot,
  DownloadSpec,
  DownloadStatus,
  DownloadStepKind,
  DownloadStepView,
  DriveSpaceInfo,
  EnsureOpts,
  EnsureResult,
  EnsureStatus,
  GalleryBlueprint,
  GalleryExport,
  GalleryFilter,
  GalleryItem,
  GalleryMetadata,
  GalleryPage,
  GenerateBatch,
  GenerateParams,
  GpuAdapter,
  GpuInfo,
  GpuVendor,
  NvidiaVariant,
  PortableKind,
  InstallStage,
  Job,
  JobHistoryItem,
  JobHistoryPage,
  JobHistorySummary,
  JobKind,
  JobProgress,
  JobQueueItem,
  JobQueueSnapshot,
  JobStage,
  JobStatus,
  LoraPack,
  LoraProgress,
  LoraVariantInfo,
  ModelFileEntry,
  PageCursor,
  PinStatus,
  ProbeStage,
  PromptToolResult,
  PromptToolsProgress,
  PromptToolsStage,
  PromptEntry,
  PromptList,
  PromptToolWeightInfo,
  RecipeCapabilities,
  ResolvedModelUrl,
  RuntimeInstall,
  RuntimePinsStatus,
  RuntimeProgress,
  RuntimeStage,
  SetDataDirResult,
  SystemSpecs,
  UpscaleKind,
  UpscaleModelInfo,
  UpscaleProgress,
  UpscaleRequest,
} from "@/lib/generated/bindings"

import type {
  Blueprint,
  BlueprintModelInfo,
  GenerateBatch,
  ProviderKind,
} from "@/lib/generated/bindings"

/** Official catalog row — same shape as `Blueprint`, source is always official. */
export type OfficialBlueprint = Blueprint
/** One model slot on a Blueprint (checkpoint / VAE / …). */
export type BlueprintModelEntry = BlueprintModelInfo
/** A model host that takes an API token (Hugging Face, CivitAI); any other link has none. */
export type ModelProvider = ProviderKind

/** Studio media tab — maps to recipe category. */
export type MediaCategory = "image" | "video" | "audio"
/** Top-level studio route, including non-media panels. */
export type StudioTab =
  MediaCategory | "creator" | "downloads" | "tools" | "settings"

/** In-memory handoff into Tools pages (not URL query - prompts can be large). */
export type ToolsHandoff = {
  imagePath?: string
  prompt?: string
  negative?: string
}

/** Recipe snapshot stored on a gallery item (replay / send-to-generate). */
export type GalleryRecipe = {
  blueprintId: string | null
  blueprintName: string | null
  category: MediaCategory
  runtime: string | null
  prompt: string
  values: Record<string, unknown>
  /** The batch the image belongs to; null for a single image or an older row. */
  batch: GenerateBatch | null
}

/** Narrowing helper - IPC stores source as string. */
export type BlueprintSource = "official" | "user"

/** Selected LoRA for generate - host resolves id → filename for the blueprint arch. */
export type LoraStackEntry = {
  id: string
  strength: number
}
