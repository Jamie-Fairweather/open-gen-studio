import type { LoraStackEntry } from "@/lib/host"
import { DEFAULT_UPSCALE_MODEL_ID } from "@/lib/setting-keys"
import { clampBatchCount } from "@/lib/generate-lane/batch-count"
import { clampOutpaint, outpaintGrows } from "@/lib/inpaint"
import { parseLayoutBoxes } from "@/lib/layout"
import {
  IMG2IMG_DENOISE_DEFAULT,
  asInpaintArea,
  clampVaryStrength,
  type StartImage,
} from "@/lib/vary"
import type {
  ImageSessionSource,
  ImageSessionV1,
  PersistedStartImage,
} from "./types"

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v)
}

function asString(v: unknown, fallback = ""): string {
  return typeof v === "string" ? v : fallback
}

function asBool(v: unknown, fallback = false): boolean {
  return typeof v === "boolean" ? v : fallback
}

function asNumber(v: unknown, fallback: number): number {
  return typeof v === "number" && Number.isFinite(v) ? v : fallback
}

function parseLoraStack(raw: unknown): LoraStackEntry[] {
  if (!Array.isArray(raw)) return []
  const out: LoraStackEntry[] = []
  for (const item of raw) {
    if (!isRecord(item)) continue
    const id = asString(item.id).trim()
    const strength = asNumber(item.strength, NaN)
    if (!id || !Number.isFinite(strength)) continue
    out.push({ id, strength })
  }
  return out
}

/** A text field, or null when it is missing, blank or not text. */
function asPath(v: unknown): string | null {
  return typeof v === "string" && v.trim() ? v : null
}

/** The start image as the session saves it: what it shows, not how it was fitted. */
function persistStartImage(
  image: StartImage | null
): PersistedStartImage | null {
  if (!image) return null
  return {
    path: image.path,
    sourceId: image.sourceId,
    maskPath: asPath(image.maskPath),
    outpaint: outpaintGrows(image.outpaint)
      ? clampOutpaint(image.outpaint)
      : null,
    inpaintArea: asInpaintArea(image.inpaintArea),
  }
}

/** Coerce a saved start image; null when there is none or it names no file. */
function parseStartImage(raw: unknown): PersistedStartImage | null {
  if (!isRecord(raw)) return null
  const path = asPath(raw.path)
  if (!path) return null
  const outpaint = isRecord(raw.outpaint) ? raw.outpaint : null
  return {
    path,
    sourceId: asPath(raw.sourceId),
    maskPath: asPath(raw.maskPath),
    outpaint: outpaintGrows(outpaint) ? clampOutpaint(outpaint) : null,
    inpaintArea: asInpaintArea(raw.inpaintArea),
  }
}

/** Snapshot image-page controls for SQLite (omits schema `v`). */
export function serializeImageSession(
  state: ImageSessionSource
): Omit<ImageSessionV1, "v"> {
  return {
    blueprintId: state.detail?.id ?? null,
    prompt: state.prompt,
    aspectId: state.aspectId,
    sideLength: state.sideLength,
    controlValues: { ...state.controlValues },
    loraStack: state.loraStack.map((e) => ({
      id: e.id,
      strength: e.strength,
    })),
    upscaleEnabled: state.upscaleEnabled,
    upscaleModelId: state.upscaleModelId,
    usduEnabled: state.usduEnabled,
    usduScale: state.usduScale === 4 ? 4 : 2,
    usduSteps: state.usduSteps,
    usduDenoise: state.usduDenoise,
    selectedGalleryId: state.selectedGalleryId,
    followLive: state.followLive,
    batchCount: state.batchCount,
    startImage: persistStartImage(state.startImage),
    varyStrength: state.varyStrength,
    editMode: state.editMode,
    layoutBoxes: state.layoutBoxes.map((b) => ({ ...b })),
  }
}

/** Coerce persisted image-session JSON; missing fields fall back to studio defaults. */
export function parseImageSessionFields(
  data: Record<string, unknown>
): Omit<ImageSessionV1, "v"> {
  const usduScale = asNumber(data.usduScale, 2)
  return {
    blueprintId: asString(data.blueprintId).trim() || null,
    prompt: asString(data.prompt),
    aspectId: asString(data.aspectId, "1:1") || "1:1",
    sideLength: asNumber(data.sideLength, 1024),
    controlValues: isRecord(data.controlValues)
      ? { ...data.controlValues }
      : {},
    loraStack: parseLoraStack(data.loraStack),
    upscaleEnabled: asBool(data.upscaleEnabled),
    upscaleModelId:
      asString(data.upscaleModelId, DEFAULT_UPSCALE_MODEL_ID) ||
      DEFAULT_UPSCALE_MODEL_ID,
    usduEnabled: asBool(data.usduEnabled),
    usduScale: usduScale === 4 ? 4 : 2,
    usduSteps: asNumber(data.usduSteps, 8),
    usduDenoise: asNumber(data.usduDenoise, 0.15),
    selectedGalleryId:
      typeof data.selectedGalleryId === "string"
        ? data.selectedGalleryId
        : null,
    followLive: asBool(data.followLive, true),
    batchCount: clampBatchCount(data.batchCount),
    startImage: parseStartImage(data.startImage),
    varyStrength: clampVaryStrength(
      asNumber(data.varyStrength, IMG2IMG_DENOISE_DEFAULT)
    ),
    editMode: asBool(data.editMode),
    layoutBoxes: parseLayoutBoxes(data.layoutBoxes),
  }
}

/** True when a restored session's controls belong on `blueprintId` (legacy sessions fit any). */
export function sessionFitsBlueprint(
  session: Pick<ImageSessionV1, "blueprintId">,
  blueprintId: string
): boolean {
  return session.blueprintId === null || session.blueprintId === blueprintId
}
