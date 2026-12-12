import type { AppRouterInstance } from "next/dist/shared/lib/app-router-context.shared-runtime"
import { vi } from "vitest"
import { FALLBACK_ARCH_DEFAULTS } from "@/lib/generated/bindings"
import type {
  Blueprint,
  BlueprintControl,
  BlueprintDetail,
  ChatAssetView,
  ChatMessage,
  ChatMessageView,
  ChatThread,
  ChatThreadView,
  DownloadJobView,
  GalleryItem,
  GalleryRecipe,
  GpuAdapter,
  GpuInfo,
  GpuVendor,
  Job,
  JobHistoryItem,
  JobHistorySummary,
  LoraPack,
  ModelLicense,
  PromptToolsModelId,
  PromptToolsModels,
  ProviderTokenStatus,
  RuntimeInstall,
  UpscaleModelInfo,
  ControlModelInfo,
} from "@/lib/host"

/** A complete `Job`; pass only the fields a test cares about. */
export function makeJob(partial: Partial<Job> = {}): Job {
  return {
    id: "job1",
    status: "queued",
    kind: "generate",
    paramsJson: "{}",
    error: null,
    createdAt: 0,
    updatedAt: 0,
    ...partial,
  }
}

/** A `JobHistorySummary` with nothing known; pass only the fields a test cares about. */
export function makeHistorySummary(
  partial: Partial<JobHistorySummary> = {}
): JobHistorySummary {
  return {
    prompt: null,
    inputPrompt: null,
    outputPrompt: null,
    inputImagePath: null,
    isEnhance: false,
    sizeLabel: null,
    seedLabel: null,
    metaLine: null,
    canRetry: false,
    ...partial,
  }
}

/** A complete finished `JobHistoryItem`; pass only the fields a test cares about. */
export function makeJobHistoryItem(
  partial: Partial<JobHistoryItem> = {}
): JobHistoryItem {
  return {
    jobId: "job1",
    kind: "generate",
    label: "Generate image",
    status: "completed",
    error: null,
    createdAt: 0,
    updatedAt: 0,
    galleryItems: [],
    summary: makeHistorySummary(),
    ...partial,
  }
}

/** A complete `RuntimeInstall`; pass only the fields a test cares about. */
export function makeRuntimeInstall(
  partial: Partial<RuntimeInstall> = {}
): RuntimeInstall {
  return {
    id: "r1",
    engine: "comfyui",
    version: "v0.1.0",
    installPath: "C:/runtimes/comfyui",
    port: null,
    installState: "installed",
    status: "stopped",
    error: null,
    lastStartError: null,
    createdAt: 0,
    updatedAt: 0,
    ...partial,
  }
}

/** A complete `Blueprint` list row; pass only the fields a test cares about. */
export function makeBlueprint(partial: Partial<Blueprint> = {}): Blueprint {
  return {
    id: "bp1",
    name: "Blueprint",
    category: "image",
    description: "",
    arch: "z-image",
    runtime: "comfyui",
    source: "official",
    minimumVramGb: null,
    modelCount: 1,
    modelsReady: 1,
    totalSizeBytes: null,
    localSizeBytes: 0,
    dir: "C:/blueprints/bp1",
    thumbnailPath: null,
    ...partial,
  }
}

/**
 * Size caps that keep the old 256–4096 range (an arch nobody has looked up),
 * for a test detail that doesn't care about its Blueprint's caps.
 */
export const OPEN_SIZE_CAPS = FALLBACK_ARCH_DEFAULTS.sizeCaps

/** A complete `BlueprintDetail`; pass only the fields a test cares about. */
export function makeBlueprintDetail(
  partial: Partial<BlueprintDetail> = {}
): BlueprintDetail {
  return {
    id: "bp1",
    name: "Blueprint",
    category: "image",
    description: "",
    source: "official",
    runtime: "comfyui",
    minimumVramGb: null,
    modelCount: 0,
    modelsReady: 0,
    controls: [],
    sizeCaps: OPEN_SIZE_CAPS,
    ...partial,
  }
}

/** A complete `BlueprintControl`; `nodeId` and `input` default to dummies. */
export function makeControl(
  partial: Partial<BlueprintControl> & Pick<BlueprintControl, "id" | "type">
): BlueprintControl {
  return { nodeId: "1", input: partial.id, ...partial }
}

/** A complete `LoraPack`; pass only the fields a test cares about. */
export function makeLoraPack(partial: Partial<LoraPack> = {}): LoraPack {
  return {
    id: "lora1",
    name: "Lora",
    description: "",
    source: "mine",
    triggerWords: [],
    defaultStrength: 1,
    strengthMin: null,
    strengthMax: null,
    arches: [],
    variants: [],
    variantsReady: 0,
    variantCount: 0,
    thumbnailPath: null,
    helperFor: [],
    ...partial,
  }
}

/** A complete `GalleryItem`; pass only the fields a test cares about. */
export function makeGalleryItem(
  partial: Partial<GalleryItem> = {}
): GalleryItem {
  return {
    id: "g1",
    jobId: null,
    path: "C:/gallery/g1.png",
    thumbnailPath: null,
    thumbnailRev: 0,
    metadataJson: "{}",
    createdAt: 0,
    favorite: false,
    category: "image",
    ...partial,
  }
}

/** A complete, untitled `ChatThread` with no messages; pass only the fields a test cares about. */
export function makeChatThread(partial: Partial<ChatThread> = {}): ChatThread {
  return {
    id: "t1",
    title: "",
    headMessageId: null,
    settingsJson: "{}",
    archived: false,
    createdAt: 0,
    updatedAt: 0,
    ...partial,
  }
}

/** A `ChatThreadView` of `thread` (default `makeChatThread()`), with `messages` (none by default). */
export function makeChatThreadView(
  thread: ChatThread = makeChatThread(),
  messages: ChatMessageView[] = []
): ChatThreadView {
  return {
    thread,
    settings: { blueprintId: null, keepUntouched: true },
    messages,
  }
}

/** A finished assistant `ChatMessage` in thread `t1`; pass only the fields a test cares about. */
export function makeChatMessage(
  partial: Partial<ChatMessage> = {}
): ChatMessage {
  return {
    id: "m1",
    threadId: "t1",
    parentId: null,
    role: "assistant",
    status: "done",
    content: "",
    partsJson: "[]",
    error: null,
    createdAt: 0,
    updatedAt: 0,
    ...partial,
  }
}

/** An output picture a message lists, from Gallery item `g1`; pass only the fields a test cares about. */
export function makeChatAsset(
  partial: Partial<ChatAssetView> = {}
): ChatAssetView {
  return {
    idx: 0,
    role: "output",
    galleryItem: makeGalleryItem(),
    path: null,
    metaJson: "{}",
    deleted: false,
    ...partial,
  }
}

/** `message` as the branch on screen lists it: its only version, with `assets`. */
export function makeChatMessageView(
  message: Partial<ChatMessage> = {},
  assets: ChatAssetView[] = []
): ChatMessageView {
  const made = makeChatMessage(message)
  return {
    message: made,
    siblingIndex: 0,
    siblingCount: 1,
    siblingIds: [made.id],
    assets,
  }
}

/** A complete `GalleryRecipe` (no blueprint, empty prompt by default). */
export function makeGalleryRecipe(
  partial: Partial<GalleryRecipe> = {}
): GalleryRecipe {
  return {
    blueprintId: null,
    blueprintName: null,
    category: "image",
    runtime: null,
    prompt: "",
    values: {},
    batch: null,
    sourceId: null,
    backgroundRemoved: false,
    chat: null,
    keepUntouchedApplied: false,
    ...partial,
  }
}

/** An open (Apache-2.0) `ModelLicense`; pass only the fields a test cares about. */
export function makeLicense(partial: Partial<ModelLicense> = {}): ModelLicense {
  return {
    name: "Apache-2.0",
    url: "https://www.apache.org/licenses/LICENSE-2.0",
    commercialUse: "yes",
    terms: "Free for any use, including commercial.",
    ...partial,
  }
}

/** A complete `UpscaleModelInfo`; pass only the fields a test cares about. */
export function makeUpscaler(
  partial: Partial<UpscaleModelInfo> = {}
): UpscaleModelInfo {
  return {
    id: "4x-nomos2-hq-dat2",
    name: "Nomos2",
    description: "",
    filename: "4x-nomos2-hq-dat2.safetensors",
    url: "https://example.com/4x-nomos2-hq-dat2.safetensors",
    scale: 4,
    kind: "sr",
    ready: true,
    isDefault: false,
    license: makeLicense(),
    ...partial,
  }
}

/** A ControlNet catalog row for SDXL that reads edges, not installed. */
export function makeControlModel(
  partial: Partial<ControlModelInfo> = {}
): ControlModelInfo {
  return {
    id: "sdxl-union-promax",
    name: "SDXL Union ProMax",
    description: "One model for every type",
    kind: "controlnet",
    family: "sdxl",
    controlTypes: ["canny"],
    styleReference: null,
    filename: "union.safetensors",
    acceptance: [],
    license: makeLicense(),
    ready: false,
    ...partial,
  }
}

/** A discrete, supported GPU adapter of `vendor`; other fields are unknown (`null`). */
export function makeGpuAdapter(
  vendor: GpuVendor,
  partial: Partial<GpuAdapter> = {}
): GpuAdapter {
  return {
    vendor,
    name: `${vendor} GPU`,
    memoryTotal: null,
    driverVersion: null,
    computeCap: null,
    cudaVersion: null,
    integrated: false,
    cudaIndex: null,
    unsupportedReason: null,
    ...partial,
  }
}

/** A complete `GpuInfo` (no GPU found by default). */
export function makeGpuInfo(partial: Partial<GpuInfo> = {}): GpuInfo {
  return {
    available: false,
    name: null,
    memoryTotal: null,
    driverVersion: null,
    vendor: null,
    nvidiaVariant: null,
    adapters: [],
    needsVendorChoice: false,
    unsupportedReason: null,
    error: null,
    ...partial,
  }
}

/** A complete `ProviderTokenStatus` (no tokens, no env vars, no errors). */
export function makeProviderTokenStatus(
  partial: Partial<ProviderTokenStatus> = {}
): ProviderTokenStatus {
  return {
    huggingface: false,
    civitai: false,
    huggingfaceEnvVar: null,
    civitaiEnvVar: null,
    huggingfaceError: null,
    civitaiError: null,
    ...partial,
  }
}

/**
 * A complete `DownloadJobView`; pass only the fields a test cares about. `kind` follows
 * `spec` unless given, as the host always sends `spec.kind`.
 */
export function makeDownloadJob(
  partial: Partial<DownloadJobView> = {}
): DownloadJobView {
  const spec = partial.spec ?? { kind: "blueprint", id: "d1" }
  return {
    id: "d1",
    spec,
    title: "Download",
    kind: spec.kind,
    status: "queued",
    error: null,
    createdAt: 0,
    updatedAt: 0,
    steps: [],
    activeLabel: null,
    downloaded: 0,
    total: null,
    providers: [],
    ...partial,
  }
}

/**
 * A `list_prompt_tools_models` answer: both Qwen3.5 models, `installed` ready, the
 * `recommended` one flagged, and `active` (by default the recommended one when installed,
 * else the first installed, like the host).
 */
export function makePromptToolsModels({
  installed = [],
  recommended = "qwen3.5-4b",
  active,
  vramBytes = null,
}: {
  installed?: PromptToolsModelId[]
  recommended?: PromptToolsModelId
  active?: PromptToolsModelId | null
  vramBytes?: number | null
} = {}): PromptToolsModels {
  const rows = [
    {
      id: "qwen3.5-9b",
      name: "Qwen3.5 9B",
      downloadBytes: 9_748_121_532,
      vramGb: 12,
    },
    {
      id: "qwen3.5-4b",
      name: "Qwen3.5 4B",
      downloadBytes: 9_319_828_320,
      vramGb: 8,
    },
  ] as const
  return {
    models: rows.map((m) => ({
      ...m,
      ready: installed.includes(m.id),
      recommended: m.id === recommended,
      license: makeLicense(),
    })),
    recommended,
    active:
      active !== undefined
        ? active
        : installed.includes(recommended)
          ? recommended
          : (installed[0] ?? null),
    vramBytes,
  }
}

/** A Next app router whose methods are all `vi.fn`s, with a fixed `bfcacheId`. */
export function makeRouter() {
  return {
    back: vi.fn(),
    forward: vi.fn(),
    refresh: vi.fn(),
    push: vi.fn(),
    replace: vi.fn(),
    prefetch: vi.fn(),
    bfcacheId: "test-route",
  } satisfies AppRouterInstance
}
