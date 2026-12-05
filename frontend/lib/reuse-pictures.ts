import type { ReuseImages } from "@/lib/host"
import {
  controlNetOf,
  type ControlImage,
  type ControlType,
} from "@/lib/controlnet"
import {
  clampOutpaint,
  inpaintSupported,
  outpaintGrows,
  type OutpaintRequest,
} from "@/lib/inpaint"
import {
  STYLE_REFERENCE_LABEL,
  styleStrengthOf,
  type StyleImage,
  type StyleReference,
} from "@/lib/style-reference"
import {
  asInpaintArea,
  editSupported,
  editsStartImage,
  varyModeOf,
  varyStrengthOf,
  type StartImage,
} from "@/lib/vary"

/** Nothing found: what an image made without any pictures gets from the host. */
export const NO_REUSE_IMAGES: ReuseImages = {
  startImage: null,
  maskPath: null,
  controlImage: null,
  styleImage: null,
}

/** Said when the picture a reused image started from is gone. */
export const START_IMAGE_GONE =
  "The picture it started from is gone. Pick a start image to edit again."

/** Said when the inpaint mask a reused image was painted with is gone. */
export const MASK_GONE =
  "The mask it was painted with is gone, so it was left out. Paint it again to inpaint."

/** Said when the control image a reused image was steered by is gone. */
export const CONTROL_IMAGE_GONE =
  "The control image it was steered by is gone. Pick one again to steer with it."

/** Said when the picture a reused image took its look from is gone. */
export const STYLE_IMAGE_GONE =
  "The picture it took its look from is gone. Pick one again to use its style."

/** The Blueprint a reuse lands on: which start-image modes it can run. */
export type ReuseTarget = {
  name?: string | null
  arch?: string | null
  flowType?: string | null
}

/**
 * What Reuse all settings puts back of the pictures an image was made from (its
 * start image and how it was used, its control image, its style reference), and
 * what to tell the user about any it couldn't.
 */
export type ReusePictures = {
  /** The image the next Generate starts from, or null to start from noise. */
  startImage: StartImage | null
  /** Edit mode: on only for an edit, on a Blueprint that can edit. */
  editMode: boolean
  /** The Vary strength it was made with; null leaves the current one. */
  varyStrength: number | null
  /** The control image, or null for none. */
  controlImage: ControlImage | null
  /** What its control image showed and how strongly; null leaves the current ones. */
  control: {
    controlType: ControlType
    strength: number
    preprocess: boolean
  } | null
  /** The picture whose look it takes, or null for none. */
  styleImage: StyleImage | null
  /** How strongly it took that look, and how; null leaves the current ones. */
  style: { strength: number; method: StyleReference | null } | null
  /** Short lines on what couldn't come back, or came back another way. */
  notes: string[]
}

/** The record `values[key]`, when it is one. */
function recordOf(
  values: Record<string, unknown>,
  key: string
): Record<string, unknown> | null {
  const raw = values[key]
  return raw && typeof raw === "object" && !Array.isArray(raw)
    ? (raw as Record<string, unknown>)
    : null
}

/** A non-blank text, or null. */
function textOf(value: unknown): string | null {
  return typeof value === "string" && value.trim() !== "" ? value : null
}

/**
 * Whether a gallery image's stored values name any picture it was made from (a
 * start image, a control image, a style reference): only then is the host asked
 * which of them are still there (`findReuseImages`).
 */
export function namesReusePictures(values: Record<string, unknown>): boolean {
  return ["img2img", "controlnet", "styleReference"].some(
    (key) => textOf(recordOf(values, key)?.path) !== null
  )
}

/**
 * Plan what Reuse all settings does with the pictures a gallery image was made
 * from, given its stored `values`, what the host `found` still there, and the
 * Blueprint it lands on (`target`).
 *
 * - The start image comes back with its mode: Edit (Edit mode on), Vary (its
 *   strength), inpaint (its mask, inpaint area and strength) or outpaint (its
 *   sides and feathering, and mask if any). `fitted` says the size already
 *   matches it, so the prompt bar doesn't fit it again.
 * - Gone: the mode and strength still come back, without the picture (or the
 *   mask), and a note says so.
 * - A Blueprint that can't run the mode: an edit is varied instead, an inpaint
 *   or outpaint varies the whole picture, and a note says so. Nothing the job
 *   couldn't run is set.
 * - An image made without a start image, control image or style reference
 *   clears the current one, so a plain generate is reproduced whole.
 */
export function planReusePictures(input: {
  values: Record<string, unknown>
  found: ReuseImages
  target: ReuseTarget | null
  fitted: boolean
}): ReusePictures {
  const { values, found, target } = input
  const name = target?.name?.trim() || "This Blueprint"
  const notes: string[] = []

  let startImage: StartImage | null = null
  let editMode = false
  let varyStrength: number | null = null
  const mode = varyModeOf(values)
  const stored = recordOf(values, "img2img")
  if (mode && stored) {
    const canInpaint = inpaintSupported(target?.arch)
    if (mode === "edit") {
      editMode = editSupported(target?.arch, target?.flowType)
      if (!editMode) {
        notes.push(
          `${name} can't edit pictures, so it varies this one instead.`
        )
      }
    } else {
      varyStrength = varyStrengthOf(values)
      if (
        editsStartImage({
          activeArch: target?.arch,
          flowType: target?.flowType,
        })
      ) {
        notes.push(
          `${name} only edits pictures, so it edits this one from the prompt instead.`
        )
      } else if (mode !== "vary" && !canInpaint) {
        notes.push(
          `${name} can't inpaint or outpaint, so it varies the whole picture.`
        )
      }
    }
    // A mask or an outpaint only goes where it is used: never on an edit, and
    // only on a Blueprint that inpaints.
    const repaints = mode !== "edit" && canInpaint
    if (!found.startImage) {
      notes.push(START_IMAGE_GONE)
    } else {
      const maskStored = repaints && textOf(stored.maskPath) !== null
      const maskPath = maskStored ? textOf(found.maskPath) : null
      if (maskStored && !maskPath) notes.push(MASK_GONE)
      // `outpaintGrows` and `clampOutpaint` read any junk as no growth.
      const sides = recordOf(
        stored,
        "outpaint"
      ) as Partial<OutpaintRequest> | null
      const outpaint =
        repaints && outpaintGrows(sides) ? clampOutpaint(sides) : null
      startImage = {
        path: found.startImage.path,
        sourceId: found.startImage.sourceId ?? null,
        fitted: input.fitted,
        ...(maskPath ? { maskPath } : {}),
        ...(outpaint ? { outpaint } : {}),
        ...(maskPath && asInpaintArea(stored.inpaintArea) === "whole"
          ? { inpaintArea: "whole" as const }
          : {}),
      }
    }
  }

  let controlImage: ControlImage | null = null
  let control: ReusePictures["control"] = null
  const controlNet = controlNetOf(values)
  if (controlNet) {
    control = {
      ...controlNet,
      preprocess: recordOf(values, "controlnet")?.preprocess === true,
    }
    if (found.controlImage) {
      controlImage = {
        path: found.controlImage.path,
        sourceId: found.controlImage.sourceId,
      }
    } else {
      notes.push(CONTROL_IMAGE_GONE)
    }
  }

  let styleImage: StyleImage | null = null
  let style: ReusePictures["style"] = null
  const styleStrength = styleStrengthOf(values)
  if (styleStrength !== null) {
    const method = recordOf(values, "styleReference")?.method
    style = {
      strength: styleStrength,
      method:
        typeof method === "string" &&
        Object.hasOwn(STYLE_REFERENCE_LABEL, method)
          ? (method as StyleReference)
          : null,
    }
    if (found.styleImage) {
      styleImage = {
        path: found.styleImage.path,
        sourceId: found.styleImage.sourceId,
      }
    } else {
      notes.push(STYLE_IMAGE_GONE)
    }
  }

  return {
    startImage,
    editMode,
    varyStrength,
    controlImage,
    control,
    styleImage,
    style,
    notes,
  }
}
