import type {
  BlueprintDetail,
  JobKind,
  JobQueueItem,
  JobStage,
  JobStatus,
  LoraPack,
  LoraStackEntry,
  StudioTab,
  UpscaleModelInfo,
} from "@/lib/host"
import type { ControlImage, ControlType } from "@/lib/controlnet"
import type { ControlModelInfo } from "@/lib/generated/bindings"
import type { LayoutBox } from "@/lib/layout"
import type { StyleImage, StyleReference } from "@/lib/style-reference"
import type { StartImage } from "@/lib/vary"

/** Studio state a Generate click needs before it can submit. */
export type PlanGenerateSubmitInput = {
  catalogReady: boolean
  blueprintId: string | null
  installed: boolean
  modelsReady?: number
  modelCount?: number
  /**
   * Whether the selected Blueprint's detail is loaded into the controls.
   * Until it is, the controls (steps, CFG, size, LoRAs) belong to another one.
   */
  detailState: "ready" | "loading" | "failed"
  prompt: string
  /**
   * LoRAs and upscale model the payload would send that are not installed.
   * Omitted means nothing is missing.
   */
  missingModels?: MissingModels
  /**
   * The Blueprint only starts from an image (`flowType: "img2img"`, `"inpaint"`
   * or `"edit"`) and no start image is set. Omitted means one isn't needed.
   */
  needsStartImage?: boolean
  /**
   * A start image goes with this Generate (Vary, inpaint or outpaint). The
   * picture guides the result, so the prompt may be empty: an empty prompt
   * with a mask fills the area from its surroundings (removing an object).
   * Not set for an Edit: its prompt is the instruction, so it is still needed.
   */
  hasStartImage?: boolean
  /**
   * The Blueprint only repaints part of an image (`flowType: "inpaint"`) and the
   * start image has no mask or outpaint. Omitted means one isn't needed.
   */
  needsMask?: boolean
  /**
   * A ControlNet control image is set for a Blueprint that takes one, but no
   * ControlNet model is picked. Omitted means none is missing.
   */
  needsControlNetModel?: boolean
  /**
   * The catalog row a style reference needs that is not installed (its
   * adapter and image encoder). Omitted or null means none is missing.
   */
  missingStyleModels?: ControlModelInfo | null
}

/** Why Generate cannot submit yet, or the Blueprint id to send. */
export type PlanGenerateSubmitResult =
  | { action: "wait-catalog" }
  | { action: "pick-blueprint" }
  | { action: "install-first" }
  | { action: "wait-detail" }
  | { action: "retry-detail" }
  | { action: "install-models-first"; missing: MissingModels }
  | { action: "need-start-image" }
  | { action: "need-mask" }
  | { action: "need-controlnet-model" }
  | { action: "install-style-models-first"; row: ControlModelInfo }
  | { action: "need-prompt" }
  | { action: "submit"; blueprintId: string }

/** What a Generate click needs to know about the GPU queue. */
export type PlanGenerateLaneInput = {
  /** Some generate Job is on the lane: running, paused or waiting. */
  generating: boolean
  /** Some Job, of any kind, holds the GPU lane: running or paused. */
  laneHeld: boolean
}

/**
 * Start a new generate lane, or enqueue behind the Job holding the GPU lane.
 * `followLive` is false when the user is already watching another generate.
 */
export type PlanGenerateLaneResult =
  | { action: "start-lane"; followLive: boolean }
  | { action: "enqueue"; followLive: boolean }

/** Queue snapshot used to drop a finished generate Job. */
export type FinishGenerateLaneInput = {
  jobId: string
  queue: readonly JobQueueItem[]
}

/** Store patch after a generate Job leaves the GPU queue. */
export type FinishGenerateLaneResult = {
  queue: JobQueueItem[]
  /** No generate Job is left, so the live preview has nothing to follow. */
  clearPreview: boolean
}

/** The `jobs://queue` fields the generate lane reads. */
export type GenerateQueueItem = Pick<
  JobQueueItem,
  "jobId" | "kind" | "status" | "chat"
>

/**
 * Where the generate lane is: `running` or `paused` when a generate Job holds
 * the GPU lane, `queued` when generate Jobs only wait (behind a Job of another
 * kind), `idle` when there are none.
 */
export type GenerateLaneState = "idle" | "queued" | "running" | "paused"

/** The generate lane read from the GPU queue, with the generate Job holding it. */
export type GenerateLane =
  | { state: "idle" | "queued"; jobId: null }
  | { state: "running" | "paused"; jobId: string }

/** Latest status line a generate Job reported (upscale, start, queue, run, pausing…). */
export type GenerateStatus = { jobId: string; message: string }

/** Sampler progress of one generate Job. */
export type GenerateStep = { jobId: string; step: number; max: number }

/** What `viewGenerateLane` reads from the studio store. */
export type ViewGenerateLaneInput = {
  queue: readonly GenerateQueueItem[]
  genStep: GenerateStep | null
  genStatus: GenerateStatus | null
}

/**
 * What the studio shows for the generate lane: its state, a status line, and
 * the sampler step of the Job holding the lane. Flat, so a shallow-equal
 * selector can return it without re-rendering on every store change.
 */
export type GenerateLaneView = {
  state: GenerateLaneState
  /** Status line, e.g. "Installing Ultimate SD Upscale…" or "Paused"; null when idle. */
  message: string | null
  /** Current sampler step while running; null before the first step. */
  step: number | null
  /** Sampler step count while running; null before the first step. */
  max: number | null
}

/** Raw `jobs://progress` fields after Prompt Tools are filtered out. */
export type PlanGenerateProgressInput = {
  stage: JobStage
  jobId: string
  step?: number | null
  max?: number | null
  previewPath?: string | null
  message?: string
}

/**
 * Store / toast patch for one generate progress event. `status` carries the
 * stage line (upscale, queue, run, pausing, cancelling) shown on the stage;
 * `paused` drops the Job's step and status so nothing looks frozen.
 */
export type PlanGenerateProgressResult =
  | { action: "runtime-start"; jobId: string; message: string }
  | { action: "status"; jobId: string; message: string }
  | { action: "dismiss-runtime" }
  | { action: "step"; jobId: string; step: number; max: number }
  | { action: "preview"; path: string }
  | { action: "paused"; jobId: string }
  | { action: "finish"; notify: null }
  | { action: "finish"; notify: "cancelled"; message: string }
  | { action: "finish"; notify: "error"; message: string }

/** `jobs://updated` fields the generate lane cares about. */
export type PlanGenerateJobUpdateInput = {
  id: string
  kind: JobKind
  status: JobStatus
  error?: string | null
}

/**
 * Terminal generate updates finish the lane; other kinds only prune
 * themselves from the queue. `partial` is a completed batch where some
 * images could not be saved.
 */
export type PlanGenerateJobUpdateResult =
  | { action: "ignore" }
  | { action: "prune" }
  | { action: "finish"; notify: null }
  | { action: "finish"; notify: "failed"; message: string }
  | { action: "finish"; notify: "partial"; message: string }
  | { action: "finish"; notify: "cancelled" }

/** Studio controls compiled into the host `generate_images` values map. */
export type BuildGenerateValuesInput = {
  prompt: string
  controlValues: Record<string, unknown>
  activeDetail: BlueprintDetail | null
  activeArch: string | null
  loraStack: LoraStackEntry[]
  loraPacks: LoraPack[]
  studioTab: StudioTab
  upscaleEnabled: boolean
  upscaleModelId: string
  usduEnabled: boolean
  usduScale: number
  usduSteps: number
  usduDenoise: number
  /** The image a Vary starts from; omitted or null starts from noise. */
  startImage?: StartImage | null
  /** How much of the start image a Vary redraws (0.05 to 1). */
  varyStrength?: number
  /**
   * Edit mode: the start image is changed as the prompt says, on a Blueprint
   * whose arch edits. Omitted or false varies it.
   */
  editMode?: boolean
  /** The image a ControlNet steers with; omitted or null steers with none. */
  controlImage?: ControlImage | null
  /** What the control image shows. */
  controlType?: ControlType
  /** ControlNet model file name in the arch's ControlNet models folder. */
  controlModel?: string
  /** How strongly the control image steers. */
  controlStrength?: number
  /** The control image is a photo: make its map first (depth, pose, line art). */
  controlPreprocess?: boolean
  /** The picture whose look the image takes; omitted or null takes none. */
  styleImage?: StyleImage | null
  /** How strongly the style reference's look is followed. */
  styleStrength?: number
  /** The way picked to run the style reference; omitted or null is the arch's first. */
  styleMethod?: StyleReference | null
  /** Boxes that place labelled things in the image; omitted or empty places none. */
  layoutBoxes?: readonly LayoutBox[]
}

/** Install state the missing-models check reads, on top of the payload input. */
export type FindMissingModelsInput = BuildGenerateValuesInput & {
  upscaleModels: UpscaleModelInfo[]
}

/** A LoRA on the stack whose file for the Blueprint's arch is not installed. */
export type MissingLora = { id: string; name: string; arch: string }

/** The Refine upscale model, when it is turned on but not installed. */
export type MissingUpscaler = { id: string; name: string }

/**
 * Extra models a generate would use that are not installed. A job sent with
 * any of these waits its turn in the GPU queue and then fails.
 */
export type MissingModels = {
  loras: MissingLora[]
  upscaler: MissingUpscaler | null
}
