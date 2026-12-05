import type { LoraStackEntry } from "@/lib/host"
import { DEFAULT_UPSCALE_MODEL_ID } from "@/lib/setting-keys"

/** Overlay saved control values onto blueprint defaults; only known control ids. */
export function overlayControlValues(
  defaults: Record<string, unknown>,
  saved: Record<string, unknown>,
  controlIds: Iterable<string>
): Record<string, unknown> {
  const allowed = new Set(controlIds)
  const next = { ...defaults }
  for (const [key, value] of Object.entries(saved)) {
    if (allowed.has(key)) next[key] = value
  }
  return next
}

/** Overlay session controlValues onto blueprint defaults; only known control ids. */
export function overlaySessionControls(
  defaults: Record<string, unknown>,
  session: { controlValues: Record<string, unknown> },
  controlIds: Iterable<string>
): Record<string, unknown> {
  return overlayControlValues(defaults, session.controlValues, controlIds)
}

/** Drop LoRAs whose pack id is no longer in the catalog. */
export function filterSessionLoras(
  stack: LoraStackEntry[],
  knownIds: Set<string>
): LoraStackEntry[] {
  return stack.filter((e) => knownIds.has(e.id))
}

/**
 * Keep a known upscale model; else this machine's default (`defaultId`, see
 * `defaultUpscaleModelId`) if present; else the stored id.
 */
export function resolveSessionUpscaleModelId(
  modelId: string,
  knownIds: Set<string>,
  defaultId: string = DEFAULT_UPSCALE_MODEL_ID
): string {
  if (knownIds.has(modelId)) return modelId
  if (knownIds.has(defaultId)) return defaultId
  return modelId || defaultId
}
