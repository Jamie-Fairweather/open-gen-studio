import type { AppMode } from "@/lib/app-mode"
import { isInstalled } from "@/lib/blueprint-helpers"
import { blueprintVramFit, hasAtLeastGb } from "@/lib/hardware-fit"
import type {
  Blueprint,
  GpuInfo,
  PromptToolsModelId,
  PromptToolsModels,
  RuntimeInstall,
  SettingKey,
  SystemSpecs,
} from "@/lib/host"

export const SETTING_FIRST_RUN_STATE = "ui_first_run_v1" satisfies SettingKey

/** Saved as "1" once the first-run wizard has finished; the only gate for the wizard. */
export const SETTING_FIRST_RUN_COMPLETE =
  "first_run_complete" satisfies SettingKey

/**
 * First-run wizard page; `resolveFirstRunStep` may skip GPU/Specs when they don't apply,
 * and the start-mode step (`mode`) and Chat model while Chat mode is off (`chatEnabled`).
 * Chat model is also skipped when the user starts in Studio.
 */
export type FirstRunStep =
  "specs" | "mode" | "storage" | "gpu" | "blueprint" | "chat-model" | "install"

/**
 * Persisted first-run snapshot (`ui_first_run_v1`); invalid/unknown `step` parses as null.
 * Older saves also carry `hfSkipped`; nothing reads it, so parsing drops it. Saves from
 * before the Chat model step have no `chatModelId` and parse with null, and saves from
 * before the start-mode step have no `startMode` and parse with null.
 */
export type FirstRunState = {
  step: FirstRunStep
  blueprintId: string | null
  /** User bypassed the under-spec hardware warning. */
  specsBypassed: boolean
  /**
   * The chat model picked on the Chat model step (a Prompt Tools model), or null before a
   * pick. Only used while Chat mode is on.
   */
  chatModelId: PromptToolsModelId | null
  /**
   * The mode picked on the start-mode step, or null before a pick. Only used while Chat
   * mode is on: Chat makes the Chat model step required, Studio skips it.
   */
  startMode: AppMode | null
}

/** Product floor for local generation (Surface / iGPU machines typically fail this). */
export const MIN_RAM_GB = 16
export const MIN_VRAM_GB = 8
/** Comfortable tier for recommended Official Blueprints. */
export const REC_RAM_GB = 32
export const REC_VRAM_GB = 16

/** Dev/test: `NEXT_PUBLIC_FORCE_FIRST_RUN_SPECS=1` in `frontend/.env.local` (not used by desktop:build). */
export function forceFirstRunSpecs(): boolean {
  const v = process.env.NEXT_PUBLIC_FORCE_FIRST_RUN_SPECS?.trim().toLowerCase()
  return v === "1" || v === "true" || v === "yes"
}

/**
 * Featured first-run Blueprints, best first; the first that fits the GPU is preselected
 * (`pickFirstRunBlueprintId`). A pick only shows as Recommended when it fits the detected
 * GPU (`partitionRecommended`). Its VRAM need and whether it needs a Hugging Face account
 * come from the manifest, not here.
 */
export const FIRST_RUN_RECOMMENDED: {
  id: string
  blurb: string
}[] = [
  {
    id: "ideogram4-6",
    blurb: "Crisp, readable text and clean layouts. Needs 16 GB.",
  },
  {
    id: "flux3-image-klein",
    blurb: "Top quality in a small model. Runs from 8 GB.",
  },
  {
    id: "krea2-turbo",
    blurb: "Fast, with a natural photo look.",
  },
]

/**
 * Backup picks: they join Recommended, after the featured ones, only when a featured pick
 * is too big for the detected GPU (`partitionRecommended`).
 */
export const FIRST_RUN_BACKUP: {
  id: string
  blurb: string
}[] = [
  {
    id: "z-image-turbo",
    blurb: "Fast and light. Runs from 8 GB.",
  },
]

const FIRST_RUN_STEPS: FirstRunStep[] = [
  "specs",
  "mode",
  "storage",
  "gpu",
  "blueprint",
  "chat-model",
  "install",
]

/** The chat models setup offers (the Prompt Tools models), largest first. */
const CHAT_MODEL_IDS = [
  "qwen3.5-9b",
  "qwen3.5-4b",
] as const satisfies readonly PromptToolsModelId[]

function parseChatModelId(raw: unknown): PromptToolsModelId | null {
  return CHAT_MODEL_IDS.find((id) => id === raw) ?? null
}

function parseSavedStartMode(raw: unknown): AppMode | null {
  return raw === "chat" || raw === "studio" ? raw : null
}

/**
 * Setup asks for a chat model and installs it: Chat mode is on and the user starts in
 * Chat. Starting in Studio skips it; Chat's own model gate asks if they switch later.
 */
export function chatModelRequired(
  chatEnabled: boolean | undefined,
  startMode: AppMode | null | undefined
): boolean {
  return Boolean(chatEnabled) && startMode === "chat"
}

/**
 * The start mode a save stands for. Saves from before the start-mode step that are
 * already past Blueprint were made when Chat always asked for its model, so they carry
 * on as Chat; earlier ones have no pick yet.
 */
export function savedStartMode(
  persisted: FirstRunState | null | undefined
): AppMode | null {
  if (!persisted) return null
  if (persisted.startMode) return persisted.startMode
  return persisted.step === "chat-model" || persisted.step === "install"
    ? "chat"
    : null
}

/**
 * The chat model to show as picked: `preferred` when the Prompt Tools model list has it,
 * else the one the host recommends for this GPU. Null until the list has loaded.
 */
export function pickChatModelId(
  models: PromptToolsModels | null | undefined,
  preferred: PromptToolsModelId | null | undefined
): PromptToolsModelId | null {
  if (!models) return null
  if (preferred && models.models.some((m) => m.id === preferred)) {
    return preferred
  }
  return models.recommended
}

/**
 * Steps older versions saved that no longer exist, and where they resume now. First-run
 * used to ask for a Hugging Face token on its own step between Blueprint and Install; the
 * token and licence dialogs now open from the Blueprint step's Continue, so a save on the
 * old step carries on to Install.
 */
const RETIRED_STEPS: Partial<Record<string, FirstRunStep>> = {
  hf: "install",
}

/** Parse persisted first-run JSON; invalid / unknown step → null. */
export function parseFirstRunState(
  raw: string | null | undefined
): FirstRunState | null {
  if (!raw?.trim()) return null
  try {
    const parsed = JSON.parse(raw) as { step?: unknown } & Partial<
      Omit<FirstRunState, "step">
    >
    if (typeof parsed.step !== "string") return null
    const step = FIRST_RUN_STEPS.find((s) => s === parsed.step)
    const resumed = step ?? RETIRED_STEPS[parsed.step]
    if (!resumed) return null
    return {
      step: resumed,
      blueprintId:
        typeof parsed.blueprintId === "string" && parsed.blueprintId.trim()
          ? parsed.blueprintId
          : null,
      specsBypassed: Boolean(parsed.specsBypassed),
      chatModelId: parseChatModelId(parsed.chatModelId),
      startMode: parseSavedStartMode(parsed.startMode),
    }
  } catch {
    return null
  }
}

/** Persist first-run wizard state as a settings string. */
export function serializeFirstRunState(state: FirstRunState): string {
  return JSON.stringify(state)
}

/**
 * ComfyUI's install job finished (including extensions). Process state is ignored: a
 * failed or stopped start never sends the user back to first-run.
 */
export function isComfyReady(
  runtimes: RuntimeInstall[] | null | undefined
): boolean {
  const comfy = runtimes?.find((r) => r.engine === "comfyui")
  if (!comfy?.installPath?.trim()) return false
  return comfy.installState === "installed"
}

/** A runtime install job is running or paused (the folder may be mid-wipe). */
export function isComfyInstalling(
  runtimes: RuntimeInstall[] | null | undefined
): boolean {
  const comfy = runtimes?.find((r) => r.engine === "comfyui")
  return comfy?.installState === "installing"
}

/** The last ComfyUI install job failed; only this (not a failed start) means "install broken". */
export function isComfyInstallFailed(
  runtimes: RuntimeInstall[] | null | undefined
): boolean {
  const comfy = runtimes?.find((r) => r.engine === "comfyui")
  return comfy?.installState === "failed"
}

/** At least one Official Blueprint has all model files on disk. */
export function hasInstalledOfficialBlueprint(
  blueprints: Blueprint[] | null | undefined
): boolean {
  return (blueprints ?? []).some(
    (bp) => bp.source === "official" && isInstalled(bp)
  )
}

/** The id of the only installed Official Blueprint, or null when there are none or several. */
export function soleInstalledOfficialBlueprintId(
  blueprints: Blueprint[] | null | undefined
): string | null {
  const installed = (blueprints ?? []).filter(
    (bp) => bp.source === "official" && isInstalled(bp)
  )
  return installed.length === 1 ? (installed[0]?.id ?? null) : null
}

/**
 * Whether first-run is done, read from saved settings. The saved flag decides. Installs
 * from before the flag existed have no flag: they count as done (and `migrate` says to
 * save the flag) when no wizard progress is saved and ComfyUI or an Official Blueprint
 * was installed. Unreadable settings (`null`) fall back to the same install check.
 */
export function resolveFirstRunComplete(opts: {
  settings: Record<string, string> | null
  runtimes: RuntimeInstall[] | null | undefined
  blueprints: Blueprint[] | null | undefined
}): { complete: boolean; migrate: boolean } {
  const { settings, runtimes, blueprints } = opts
  if (settings?.[SETTING_FIRST_RUN_COMPLETE]?.trim() === "1") {
    return { complete: true, migrate: false }
  }
  // Mid-wizard: the overlay saves its step on every move and clears it when done.
  if (parseFirstRunState(settings?.[SETTING_FIRST_RUN_STATE]) !== null) {
    return { complete: false, migrate: false }
  }
  const comfy = runtimes?.find((r) => r.engine === "comfyui")
  const setUpBefore =
    Boolean(comfy?.installPath?.trim()) ||
    hasInstalledOfficialBlueprint(blueprints)
  return { complete: setUpBefore, migrate: setUpBefore }
}

/**
 * Studio is covered by the first-run wizard only while first-run is not done. Unknown
 * (`null`, settings not read yet) never shows it; uninstalling Blueprints or a failed
 * ComfyUI start later never brings it back.
 */
export function needsFirstRun(firstRunComplete: boolean | null): boolean {
  if (forceFirstRunSpecs()) return true
  return firstRunComplete === false
}

/** GPU vendor picker is required and nothing is saved yet. */
export function needsGpuStep(
  gpu: GpuInfo | null,
  savedVendor: string | null | undefined
): boolean {
  if (!gpu?.needsVendorChoice) return false
  return !savedVendor?.trim()
}

/** Bytes → GiB (1024³); null/non-finite/≤0 stay unknown. */
export function bytesToGb(bytes: number | null | undefined): number | null {
  if (bytes == null || !Number.isFinite(bytes) || bytes <= 0) return null
  return bytes / (1024 * 1024 * 1024)
}

/** Best VRAM from GpuInfo adapters (same strings the GPU step already shows). */
export function vramBytesFromGpu(
  gpu: GpuInfo | null | undefined
): number | null {
  if (!gpu) return null
  let maxBytes = 0
  for (const raw of [
    gpu.memoryTotal,
    ...gpu.adapters.map((a) => a.memoryTotal),
  ]) {
    const bytes = memoryTotalToBytes(raw)
    if (bytes != null && bytes > maxBytes) maxBytes = bytes
  }
  return maxBytes > 0 ? maxBytes : null
}

function memoryTotalToBytes(raw: string | null | undefined): number | null {
  if (!raw?.trim()) return null
  const match = raw.trim().match(/^([\d.]+)\s*(mi?b|gi?b|ti?b)?/i)
  if (!match) return null
  const n = Number(match[1])
  if (!Number.isFinite(n) || n <= 0) return null
  const unit = (match[2] ?? "mib").toLowerCase()
  if (unit.startsWith("t")) return n * 1024 ** 4
  if (unit.startsWith("g")) return n * 1024 ** 3
  return n * 1024 ** 2
}

/** Fill gaps when getSystemSpecs fails/partial — GPU step data is the source of truth for VRAM. */
export function mergeSystemSpecs(
  specs: SystemSpecs | null | undefined,
  gpu: GpuInfo | null | undefined
): SystemSpecs {
  const fromGpu = vramBytesFromGpu(gpu)
  return {
    ramBytes: specs?.ramBytes ?? null,
    vramBytes: fromGpu ?? specs?.vramBytes ?? null,
    gpuName:
      gpu?.name ??
      gpu?.adapters.find((a) => a.vendor === "nvidia")?.name ??
      gpu?.adapters[0]?.name ??
      specs?.gpuName ??
      null,
  }
}

/**
 * True when RAM and VRAM both clear the product floor, with `MEMORY_TOLERANCE` slack so a
 * 16 GB / 8 GB PC passes. Unknown VRAM fails closed.
 */
export function meetsMinimumSpecs(
  specs: SystemSpecs | null | undefined
): boolean {
  if (!specs) return false
  return (
    hasAtLeastGb(bytesToGb(specs.ramBytes), MIN_RAM_GB) &&
    hasAtLeastGb(bytesToGb(specs.vramBytes), MIN_VRAM_GB)
  )
}

/** Why the GPU setup would use can't run its ComfyUI build (from detection), or null. */
export function gpuUnsupportedReason(
  gpu: GpuInfo | null | undefined
): string | null {
  return gpu?.unsupportedReason?.trim() || null
}

/**
 * The PC is below the floor: short on RAM / VRAM, or its GPU can't run the build setup would
 * download. Either way the Hardware step warns before anything is downloaded.
 */
export function belowHardwareFloor(
  specs: SystemSpecs | null | undefined,
  gpu: GpuInfo | null | undefined
): boolean {
  return !meetsMinimumSpecs(specs) || gpuUnsupportedReason(gpu) != null
}

/** Show Hardware step unless the user already bypassed (or force-flag). */
export function needsSpecsStep(opts: {
  specs: SystemSpecs | null | undefined
  gpu?: GpuInfo | null
  specsBypassed: boolean
}): boolean {
  if (opts.specsBypassed) return false
  if (forceFirstRunSpecs()) return true
  return belowHardwareFloor(opts.specs, opts.gpu)
}

/** After Storage: GPU picker if needed, otherwise Blueprint. */
export function stepAfterStorage(
  gpu: GpuInfo | null,
  savedVendor: string | null | undefined
): FirstRunStep {
  return needsGpuStep(gpu, savedVendor) ? "gpu" : "blueprint"
}

/**
 * First-run order: Specs (if under min) → start mode (while Chat mode is on) → Storage →
 * GPU (if needed) → Blueprint → Chat model (while Chat mode is on and the user starts in
 * Chat) → Install. A pick that needs a token asks for it (and its licences) on the
 * Blueprint step.
 */
export function resolveFirstRunStep(opts: {
  persisted: FirstRunState | null
  gpu: GpuInfo | null
  savedVendor: string | null | undefined
  storageChosen: boolean
  specs: SystemSpecs | null
  /**
   * Chat mode is on, so setup asks how to start, and for a chat model when starting in
   * Chat. Off when left out.
   */
  chatEnabled?: boolean
}): FirstRunStep {
  const { persisted, gpu, savedVendor, storageChosen, specs } = opts
  // Force flag: re-show Hardware on each cold start (session Continue still works).
  const specsBypassed = forceFirstRunSpecs()
    ? false
    : Boolean(persisted?.specsBypassed)
  if (needsSpecsStep({ specs, gpu, specsBypassed })) return "specs"
  // While Chat mode is on, setup asks how to start before anything else is picked.
  const startMode = savedStartMode(persisted)
  if (opts.chatEnabled && !startMode) return "mode"
  if (!storageChosen) return "storage"
  const afterStorage = stepAfterStorage(gpu, savedVendor)
  // Chat model and Install need a pick and a saved GPU: the ComfyUI download is built for
  // that GPU. Starting in Chat, Install also needs a chat model pick, so a save from
  // before that step asks for one first. With Chat off, or starting in Studio, the Chat
  // model step doesn't apply.
  if (
    (persisted?.step === "install" || persisted?.step === "chat-model") &&
    persisted.blueprintId &&
    afterStorage === "blueprint"
  ) {
    if (!chatModelRequired(opts.chatEnabled, startMode)) return "install"
    return persisted.step === "install" && persisted.chatModelId
      ? "install"
      : "chat-model"
  }
  // Everything else (Specs, Storage, GPU, Blueprint, nothing saved) resumes at the first
  // step after Storage that still applies.
  return afterStorage
}

/**
 * Official image Blueprints for first-run, including ones that need a token: picking one
 * asks for the token and licences before Install (see `needsAccount`).
 */
export function officialBlueprintsForFirstRun(
  blueprints: Blueprint[]
): Blueprint[] {
  return blueprints.filter(
    (bp) => bp.source === "official" && bp.category === "image"
  )
}

/**
 * The Blueprint's downloads need a Hugging Face token (and licences accepted there) or a
 * CivitAI key, so setup runs the token dialogs before Install.
 */
export function needsAccount(
  bp: Pick<Blueprint, "requiresHfToken" | "requiresCivitaiToken">
): boolean {
  return Boolean(bp.requiresHfToken || bp.requiresCivitaiToken)
}

/**
 * The pick to suggest when the user won't set up an account: the best featured pick that
 * needs no token and fits `vramGb`, else the first other such pick (name order); null when
 * there is none.
 */
export function noAccountPick(
  blueprints: Blueprint[],
  vramGb: number | null = null
): Blueprint | null {
  const { recommended, rest } = partitionRecommended(blueprints, vramGb)
  const fits = (bp: Blueprint) =>
    !needsAccount(bp) &&
    blueprintVramFit(bp.minimumVramGb, vramGb) !== "needs-more"
  return recommended.find(fits) ?? rest.find(fits) ?? null
}

/**
 * Split first-run packs into featured ids vs the rest (name-sorted). A featured pack that
 * needs more VRAM than `vramGb` drops into the rest, so an 8 GB user is never told to start
 * with a 16 GB model; the backup picks ({@link FIRST_RUN_BACKUP}) that fit then join the
 * end of Recommended. Unknown VRAM keeps every featured pack and adds no backups.
 */
export function partitionRecommended(
  blueprints: Blueprint[],
  vramGb: number | null = null
): {
  recommended: Blueprint[]
  rest: Blueprint[]
} {
  const byId = new Map(blueprints.map((bp) => [bp.id, bp]))
  const fits = (bp: Blueprint) =>
    blueprintVramFit(bp.minimumVramGb, vramGb) !== "needs-more"
  const featured = FIRST_RUN_RECOMMENDED.flatMap(({ id }) => byId.get(id) ?? [])
  const recommended = featured.filter(fits)
  if (recommended.length < featured.length) {
    for (const { id } of FIRST_RUN_BACKUP) {
      const bp = byId.get(id)
      if (bp && fits(bp)) recommended.push(bp)
    }
  }
  const recommendedIds = new Set(recommended.map((bp) => bp.id))
  const rest = blueprints
    .filter((bp) => !recommendedIds.has(bp.id))
    .toSorted((a, b) => a.name.localeCompare(b.name))
  return { recommended, rest }
}

/** Marketing blurb for a featured first-run Blueprint id. */
export function recommendedBlurb(id: string): string | null {
  return (
    [...FIRST_RUN_RECOMMENDED, ...FIRST_RUN_BACKUP].find((r) => r.id === id)
      ?.blurb ?? null
  )
}

/** Display GB for Hardware copy; floors so 15.6GB cannot look like 16. */
export function formatSpecGb(gb: number | null | undefined): string {
  if (gb == null || !Number.isFinite(gb)) return "Unknown"
  // Floor to one decimal so 15.6GB doesn't round up past a 16GB minimum.
  const rounded = Math.floor(gb * 10) / 10
  return Number.isInteger(rounded)
    ? `${rounded} GB`
    : `${rounded.toFixed(1)} GB`
}
