import type { UnlistenFn } from "@tauri-apps/api/event"
import { events } from "@/lib/generated/bindings"
import type {
  BlueprintProbe,
  BlueprintProgress,
  DataDirProgress,
  DownloadProgress,
  DownloadSnapshot,
  GalleryItem,
  Job,
  JobProgress,
  JobQueueSnapshot,
  LoraProgress,
  OfficialBlueprint,
  PromptToolsProgress,
  RuntimeInstall,
  RuntimeProgress,
  UpscaleProgress,
} from "./types"

// Every channel below is a typed Rust event (`events` in the generated bindings): its name
// and payload come from one Rust type, so they can't drift apart.

/** Fired on `gallery://deleted` after a gallery item is removed. */
export function onGalleryDeleted(
  handler: (id: string) => void
): Promise<UnlistenFn> {
  return events.galleryDeleted.listen((e) => handler(e.payload))
}

/** Fired on `jobs://updated` when a single job's status or fields change. */
export function onJobsUpdated(
  handler: (job: Job) => void
): Promise<UnlistenFn> {
  return events.jobsUpdated.listen((e) => handler(e.payload))
}

/**
 * Fired on `gallery://added` when a generate saves an image. It goes at the top of the
 * gallery even when a search or filter would hide it, so the stage can show it.
 */
export function onGalleryAdded(
  handler: (item: GalleryItem) => void
): Promise<UnlistenFn> {
  return events.galleryAdded.listen((e) => handler(e.payload))
}

/**
 * Fired on `gallery://updated` when a gallery item is rewritten (e.g. its thumbnail was
 * made). Patch a listed row only: it may be one the current filter hides.
 */
export function onGalleryUpdated(
  handler: (item: GalleryItem) => void
): Promise<UnlistenFn> {
  return events.galleryUpdated.listen((e) => handler(e.payload))
}

/** Byte-level download ticks via `downloads://progress`. */
export function onDownloadProgress(
  handler: (progress: DownloadProgress) => void
): Promise<UnlistenFn> {
  return events.downloadsProgress.listen((e) => handler(e.payload))
}

/** Full download-manager snapshot via `downloads://manager`. */
export function onDownloadManager(
  handler: (snapshot: DownloadSnapshot) => void
): Promise<UnlistenFn> {
  return events.downloadsManager.listen((e) => handler(e.payload))
}

/** Fired on `loras://updated` when a LoRA pack is installed, saved, or removed. */
export function onLorasUpdated(
  handler: (id: string) => void
): Promise<UnlistenFn> {
  return events.lorasUpdated.listen((e) => handler(e.payload))
}

/**
 * Install result for a LoRA variant via `loras://progress`. Only says ready / failed:
 * reload the catalog on `loras://updated`, which follows a successful install.
 */
export function onLoraProgress(
  handler: (progress: LoraProgress) => void
): Promise<UnlistenFn> {
  return events.lorasProgress.listen((e) => handler(e.payload))
}

/** Fired on `upscale://updated` when an upscale model or node is installed or removed. */
export function onUpscalersUpdated(
  handler: (id: string) => void
): Promise<UnlistenFn> {
  return events.upscaleUpdated.listen((e) => handler(e.payload))
}

/**
 * Upscale install ticks via `upscale://progress`. Reload the catalog on
 * `upscale://updated`, which follows a successful install.
 */
export function onUpscaleProgress(
  handler: (progress: UpscaleProgress) => void
): Promise<UnlistenFn> {
  return events.upscaleProgress.listen((e) => handler(e.payload))
}

/** Prompt Tools install ticks via `prompt-tools://progress` (runs report on `jobs://progress`). */
export function onPromptToolsProgress(
  handler: (progress: PromptToolsProgress) => void
): Promise<UnlistenFn> {
  return events.promptToolsProgress.listen((e) => handler(e.payload))
}

/** Step / preview ticks and the one final done / error per job via `jobs://progress`. */
export function onJobProgress(
  handler: (progress: JobProgress) => void
): Promise<UnlistenFn> {
  return events.jobsProgress.listen((e) => handler(e.payload))
}

/** GPU-queue snapshot via `jobs://queue`. */
export function onJobQueue(
  handler: (snapshot: JobQueueSnapshot) => void
): Promise<UnlistenFn> {
  return events.jobsQueue.listen((e) => handler(e.payload))
}

/** Fired on `jobs://history` (no payload) when finished jobs change. */
export function onJobHistory(handler: () => void): Promise<UnlistenFn> {
  return events.jobsHistory.listen(() => handler())
}

/** Blueprint install result via `blueprints://progress` (bytes are on the download events). */
export function onBlueprintProgress(
  handler: (progress: BlueprintProgress) => void
): Promise<UnlistenFn> {
  return events.blueprintsProgress.listen((e) => handler(e.payload))
}

/** Fired on `blueprints://updated` when a pack is installed, saved, or removed. */
export function onBlueprintsUpdated(
  handler: (blueprintId: string) => void
): Promise<UnlistenFn> {
  return events.blueprintsUpdated.listen((e) => handler(e.payload))
}

/** Fired on `blueprints://sizes` when background remote size probes finish. */
export function onBlueprintSizes(
  handler: (blueprints: OfficialBlueprint[]) => void
): Promise<UnlistenFn> {
  return events.blueprintsSizes.listen((e) => handler(e.payload))
}

/** Fired on `blueprints://probe` when a remote size probe starts or ends. */
export function onBlueprintProbe(
  handler: (probe: BlueprintProbe) => void
): Promise<UnlistenFn> {
  return events.blueprintsProbe.listen((e) => handler(e.payload))
}

/** Fired on `runtimes://updated` when a runtime install record changes. */
export function onRuntimesUpdated(
  handler: (runtime: RuntimeInstall) => void
): Promise<UnlistenFn> {
  return events.runtimesUpdated.listen((e) => handler(e.payload))
}

/** Runtime install / start ticks via `runtimes://progress`. */
export function onRuntimeProgress(
  handler: (progress: RuntimeProgress) => void
): Promise<UnlistenFn> {
  return events.runtimesProgress.listen((e) => handler(e.payload))
}

/** Data-directory move ticks via `data-dir://progress`. */
export function onDataDirProgress(
  handler: (progress: DataDirProgress) => void
): Promise<UnlistenFn> {
  return events.dataDirProgress.listen((e) => handler(e.payload))
}

/** Fired on `data-dir://close-blocked` when quit is refused mid-move. */
export function onDataDirCloseBlocked(
  handler: (message: string) => void
): Promise<UnlistenFn> {
  return events.dataDirCloseBlocked.listen((e) => handler(e.payload))
}
