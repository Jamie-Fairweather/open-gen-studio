import type { BlueprintDetail } from "@/lib/host"
import {
  applyReuseAllSettings,
  lorasFromRecipe,
  upscaleFromRecipe,
} from "@/lib/blueprint-helpers"
import { normalizeControlValues } from "@/lib/control-values"
import {
  SIDE_LENGTH_DEFAULT,
  nearestFittingSideLength,
  sizeFitsLimits,
  sizeFromAspectAndSide,
  sizeLimitsOf,
  syncSizeControls,
  type SizeLimits,
} from "@/lib/image-size"
import { notifyHostError } from "@/lib/host-error"
import { notifyInfo } from "@/lib/notify"
import {
  blueprintSession,
  defaultsFromBlueprintDetail,
  overlayControlValues,
  overlaySessionControls,
  persistPreferredBlueprint,
  sessionFitsBlueprint,
} from "@/lib/blueprint-session"
import { flushPersistImageSession } from "@/components/studio/slices/session-persist"
import { computeTabBlueprints } from "@/components/studio/slices/tab-compute"
import { useStudioStore } from "@/components/studio/store"

type Store = ReturnType<typeof useStudioStore.getState>

/** Parse width/height from control values and sync aspect/side length into the store. */
export function applySyncedSizeFromValues(
  store: Store,
  values: Record<string, unknown>
): { width: number; height: number } | null {
  const width = Number(values.width)
  const height = Number(values.height)
  if (!Number.isFinite(width) || !Number.isFinite(height)) return null
  const synced = syncSizeControls(width, height)
  store.setAspectId(synced.aspectId)
  store.setSideLength(synced.sideLength)
  return { width, height }
}

/** One notice for a size the new Blueprint can't make, so a new one replaces the last. */
const SIZE_LIMIT_TOAST_ID = "size-limit"

type Size = { width: number; height: number }

/** The size the studio shows now, read live (not from a snapshot taken before a set). */
function currentSize(): Size {
  const { aspectId, sideLength } = useStudioStore.getState()
  return sizeFromAspectAndSide(aspectId, sideLength || SIDE_LENGTH_DEFAULT)
}

/** A positive width×height from control values; null when either is missing. */
function sizeOf(values: Record<string, unknown>): Size | null {
  const width = Number(values.width)
  const height = Number(values.height)
  return width > 0 && height > 0 ? { width, height } : null
}

/** "768", or "768 wide" when the width and height limits differ. */
function limitLabel(
  limit: number,
  side: "wide" | "tall",
  sameBoth: boolean
): string {
  return sameBoth ? String(limit) : `${limit} ${side}`
}

/** What the size notice says: the limit `size` broke, and the new side length. */
function sizeLimitNote(
  name: string,
  size: Size,
  limits: SizeLimits,
  sideLength: number
): string {
  const { minWidth, maxWidth, minHeight, maxHeight } = limits
  const after = `so the size was set to ${sideLength}.`
  if (maxWidth != null && size.width > maxWidth) {
    const label = limitLabel(maxWidth, "wide", maxWidth === maxHeight)
    return `${name} works up to ${label}, ${after}`
  }
  if (maxHeight != null && size.height > maxHeight) {
    const label = limitLabel(maxHeight, "tall", maxWidth === maxHeight)
    return `${name} works up to ${label}, ${after}`
  }
  if (minWidth != null && size.width < minWidth) {
    const label = limitLabel(minWidth, "wide", minWidth === minHeight)
    return `${name} needs at least ${label}, ${after}`
  }
  const label = limitLabel(minHeight ?? 0, "tall", minWidth === minHeight)
  return `${name} needs at least ${label}, ${after}`
}

/**
 * `size` when the Blueprint's size controls take it. Otherwise the nearest
 * side length that fits at the current aspect, set on the size picker and
 * said in a notice. With no side length that fits, `size` is left for the
 * per-control clamp.
 */
function fitSizeToBlueprint(
  store: Store,
  detail: BlueprintDetail,
  size: Size
): Size {
  const limits = sizeLimitsOf(detail.controls)
  if (sizeFitsLimits(size, limits)) return size
  const { aspectId, sideLength } = useStudioStore.getState()
  const fitted = nearestFittingSideLength(aspectId, sideLength, limits)
  if (fitted === null) return size
  store.setSideLength(fitted)
  notifyInfo(
    "Size changed",
    sizeLimitNote(detail.name, size, limits, fitted),
    SIZE_LIMIT_TOAST_ID
  )
  return sizeFromAspectAndSide(aspectId, fitted)
}

/**
 * The size a Blueprint load uses. The aspect and size are the user's, not the
 * Blueprint's: a switch keeps them (fitted to the Blueprint's limits), a
 * restored session keeps its saved one, and "Reuse all settings" takes the
 * image's own. Only before the user has a size (a fresh install, nothing
 * saved) does the Blueprint's default size apply.
 */
function resolveSizeControls(
  store: Store,
  detail: BlueprintDetail,
  values: Record<string, unknown>,
  opts: {
    recipe: NonNullable<typeof blueprintSession.pendingRecipe> | null
    pending: NonNullable<typeof blueprintSession.pendingSession> | null
    prevControlValues: Record<string, unknown>
  }
): Record<string, unknown> {
  const hasW = detail.controls.some((c) => c.id === "width")
  const hasH = detail.controls.some((c) => c.id === "height")
  if (!hasW || !hasH) return values

  const { recipe, pending, prevControlValues } = opts
  if (recipe) {
    // Reproducing an image: its own size, as it was made.
    applySyncedSizeFromValues(store, values)
    return values
  }
  let kept: Size
  if (pending) {
    // The saved session's size, on the size picker since startup. A session
    // saved for another Blueprint still holds the user's size.
    kept =
      sizeOf(pending.controlValues) ??
      sizeFromAspectAndSide(
        pending.aspectId,
        pending.sideLength || SIDE_LENGTH_DEFAULT
      )
  } else if (useStudioStore.getState().sizeChosen) {
    // A switch (or a reload): the size the studio showed before it.
    kept = sizeOf(prevControlValues) ?? currentSize()
  } else {
    // No size of the user's yet: the pack's own (SD 1.5 is 512x512), shown
    // on the size picker. A pack with no size defaults keeps the global one.
    if (applySyncedSizeFromValues(store, values) !== null) return values
    kept = currentSize()
  }
  return { ...values, ...fitSizeToBlueprint(store, detail, kept) }
}

/**
 * Apply a freshly loaded Blueprint detail into the studio store, resolving
 * recipe reuse, pending image session, or stashed control values.
 */
export function applyLoadedBlueprintDetail(detail: BlueprintDetail): void {
  const store = useStudioStore.getState()
  const prevDetailId = store.detail?.id ?? null
  const prevControlValues = store.controlValues
  // A pick forces pack defaults only onto the Blueprint that was picked.
  const forceDefaults = blueprintSession.forceDefaultsId === detail.id
  if (forceDefaults) blueprintSession.forceDefaultsId = null
  // Snapshot leaving blueprint so image↔video/audio round-trips keep seed/etc.
  if (prevDetailId && prevDetailId !== detail.id) {
    blueprintSession.controlValuesByBlueprintId[prevDetailId] = {
      ...prevControlValues,
    }
  }
  store.setDetail(detail)
  if (store.detailLoad?.id === detail.id) store.setDetailLoad(null)
  // A recipe only lands on the Blueprint it was made with. Another load in
  // between (e.g. the old tab's Blueprint) leaves it waiting.
  const waitingRecipe = blueprintSession.pendingRecipe
  const recipe = waitingRecipe?.blueprintId === detail.id ? waitingRecipe : null
  if (recipe) blueprintSession.pendingRecipe = null
  // Recipe (user reuse) wins over restored session for this detail load.
  // Explicit picker/first-run select skips session so pack steps/CFG apply.
  const pending =
    recipe || forceDefaults ? null : blueprintSession.pendingSession
  if (recipe || blueprintSession.pendingSession) {
    blueprintSession.pendingSession = null
  }
  // Saved controls only restore onto the Blueprint they came from. For any
  // other one, stash them so opening their Blueprint later still restores them.
  const session =
    pending && sessionFitsBlueprint(pending, detail.id) ? pending : null
  if (pending && !session && pending.blueprintId) {
    blueprintSession.controlValuesByBlueprintId[pending.blueprintId] = {
      ...pending.controlValues,
    }
  }
  const controlIds = detail.controls.map((c) => c.id)
  const next = defaultsFromBlueprintDetail(detail)
  let values = recipe ? applyReuseAllSettings(next, recipe) : next
  if (recipe) {
    store.setLoraStack(lorasFromRecipe(recipe, store.loraPacks))
    const up = upscaleFromRecipe(recipe, detail.arch)
    store.setUpscaleEnabled(up.enabled)
    store.setUpscaleModelId(up.modelId)
    store.setUsduEnabled(up.usduEnabled)
    store.setUsduScale(up.usduScale)
    store.setUsduSteps(up.usduSteps)
    store.setUsduDenoise(up.usduDenoise)
  } else if (session) {
    values = overlaySessionControls(next, session, controlIds)
    store.setAspectId(session.aspectId)
    store.setSideLength(session.sideLength)
  } else if (!forceDefaults && prevDetailId === detail.id) {
    // Same blueprint re-load (e.g. effect re-run) — keep live values.
    values = overlayControlValues(next, prevControlValues, controlIds)
  } else if (!forceDefaults) {
    const stashed = blueprintSession.controlValuesByBlueprintId[detail.id]
    if (stashed) values = overlayControlValues(next, stashed, controlIds)
  }
  values = resolveSizeControls(store, detail, values, {
    recipe,
    pending,
    prevControlValues,
  })
  // Reused, restored or stashed values may be out of this Blueprint's range
  // (a reused CFG 0.8, a negative seed): store what the controls show.
  store.setControlValues(normalizeControlValues(detail.controls, values))
  if (recipe?.prompt) {
    store.setPrompt(recipe.prompt)
  }
  const hadSession = Boolean(session)
  blueprintSession.suppressImagePersist = false
  if (hadSession) flushPersistImageSession()
}

/**
 * A Blueprint detail failed to load. Drops anything waiting on it, then goes
 * back to the Blueprint that is still loaded on this tab, so its settings
 * stay whole. With nothing to go back to, the load is marked failed and
 * Generate retries it.
 */
export function failBlueprintDetailLoad(id: string, error: unknown): void {
  const store = useStudioStore.getState()
  blueprintSession.pendingSession = null
  blueprintSession.pendingRecipe = null
  blueprintSession.suppressImagePersist = false
  const loaded = store.detail
  const tabBlueprints = computeTabBlueprints(store.blueprints, store.studioTab)
  const name = tabBlueprints.find((bp) => bp.id === id)?.name ?? id
  const title = `Couldn't load ${name}`
  if (
    loaded &&
    loaded.id !== id &&
    tabBlueprints.some((bp) => bp.id === loaded.id)
  ) {
    // Reloads the kept Blueprint with its live values, not pack defaults.
    blueprintSession.forceDefaultsId = null
    blueprintSession.preferredBlueprintId = loaded.id
    persistPreferredBlueprint(loaded.id)
    store.setDetailLoad(null)
    store.setSelectedId(loaded.id)
    notifyHostError(error, title, { note: `Still using ${loaded.name}.` })
    return
  }
  store.setDetailLoad({ id, status: "failed" })
  notifyHostError(error, title, { note: "Press Generate to try again." })
}
