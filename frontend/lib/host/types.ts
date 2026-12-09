/** IPC DTOs from Rust (`bun run ipc:types`). Prefer these over importing bindings. */
export type {
  AvailableUpdate,
  UpdateBlocker,
  UpdateChannel,
  UpdateProgress,
  CatalogOrigin,
  CatalogProgress,
  Blueprint,
  BlueprintControl,
  BlueprintDetail,
  BlueprintProbe,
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
  FileCheckProgress,
  ChatAssetView,
  ChatImageInput,
  ChatJobRef,
  ChatMessage,
  ChatMessageUpdated,
  ChatMessageView,
  ChatPictureRef,
  ChatRole,
  ChatStatus,
  ChatThread,
  ChatThreadSettings,
  ChatThreadUpdated,
  ChatThreadView,
  ChatTurnStarted,
  ChatPart,
  ConfirmPart,
  InstallModelPart,
  InstallUpscalerPart,
  ModelKind,
  ModelPurpose,
  ReplyPart,
  ToolCall,
  ToolResultPart,
  KeepUntouchedRecord,
  GalleryBlueprint,
  GalleryChatFilter,
  GalleryExport,
  GalleryFilter,
  GalleryItem,
  GalleryMetadata,
  GalleryPage,
  GalleryRescan,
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
  JobUpdated,
  LoraPack,
  LoraVariantInfo,
  MediaCategory,
  ModelFileEntry,
  ModelLicense,
  CommercialUse,
  AcceptanceGate,
  PageCursor,
  PinStatus,
  ProbeStage,
  PromptToolsResult,
  PromptEntry,
  PromptList,
  PromptToolsModelId,
  PromptToolsModelInfo,
  PromptToolsModels,
  RecipeCapabilities,
  ResolvedModelUrl,
  ReuseImage,
  ReuseImages,
  RuntimeInstall,
  RuntimePinsStatus,
  RuntimeProgress,
  RuntimeStage,
  SetDataDirResult,
  SystemSpecs,
  UninstallSummary,
  UpscaleKind,
  UpscaleModelInfo,
  UpscaleRequest,
  ControlModelInfo,
  CustomNodeInfo,
  StyleReference,
  StyleReferenceRequest,
} from "@/lib/generated/bindings"

import type {
  Blueprint,
  BlueprintModelInfo,
  ChatJobRef,
  GenerateBatch,
  MediaCategory,
  ProviderKind,
} from "@/lib/generated/bindings"

/** Official catalog row — same shape as `Blueprint`, source is always official. */
export type OfficialBlueprint = Blueprint
/** One model slot on a Blueprint (checkpoint / VAE / …). */
export type BlueprintModelEntry = BlueprintModelInfo
/** A model host that takes an API token (Hugging Face, CivitAI); any other link has none. */
export type ModelProvider = ProviderKind

/**
 * Top-level studio route, including non-media panels. Chat is a place in the app, not a
 * kind of output, so it is not a `MediaCategory`.
 */
export type StudioTab =
  MediaCategory | "chat" | "creator" | "downloads" | "tools" | "settings"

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
  /**
   * The gallery image this one was made from (an Upscale of it, a Vary started from
   * it, or a Remove background of it); null when it was made from scratch, or by an
   * older build.
   */
  sourceId: string | null
  /** Made by Remove background: `sourceId`'s picture with only its subject kept. */
  backgroundRemoved: boolean
  /** The chat message that made it; null when it was not made in Chat mode. */
  chat: ChatJobRef | null
  /**
   * A chat Edit whose "keep untouched areas" pass blended the original back in
   * (`keepUntouched.applied`). Reuse rebuilds the raw edit, so it won't match this picture.
   */
  keepUntouchedApplied: boolean
}

/** Selected LoRA for generate - host resolves id → filename for the blueprint arch. */
export type LoraStackEntry = {
  id: string
  strength: number
}
