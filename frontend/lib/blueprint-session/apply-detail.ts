import type { BlueprintDetail } from "@/lib/host"
import {
  applyReuseAllSettings,
  lorasFromRecipe,
  upscaleFromRecipe,
} from "@/lib/blueprint-helpers"
import { normalizeControlValues } from "@/lib/control-values"
import {
  SIDE_LENGTH_DEFAULT,
  sizeFromAspectAndSide,
  syncSizeControls,
} from "@/lib/image-size"
import { notifyError } from "@/lib/notify"
import { flushPersistImageSession } from "@/components/studio/slices/session-persist"
import { computeTabBlueprints } from "@/components/studio/slices/tab-compute"
import { useStudioStore } from "@/components/studio/store"
import { studioRefs } from "@/components/studio/studio-refs"
import { defaultsFromBlueprintDetail } from "./defaults"
import { sessionFitsBlueprint } from "./image-persist"
import { overlayControlValues, overlaySessionControls } from "./overlay"
import { persistPreferredBlueprint } from "./pick"
import { blueprintSession } from "./state"

type Store = ReturnType<typeof useStudioStore.getState>

/** Parse width/height from control values and sync aspect/side length into the store. */
export function applySyncedSizeFromValues(
  store: Store,
  values: Record<string, unknown>,
  options: { persistToRefs: boolean }
): { width: number; height: number } | null {
  const width = Number(values.width)
  const height = Number(values.height)
  if (!Number.isFinite(width) || !Number.isFinite(height)) return null
  const synced = syncSizeControls(width, height)
  if (options.persistToRefs) {
    studioRefs.aspectId = synced.aspectId
    studioRefs.sideLength = synced.sideLength
  }
  store.setAspectId(synced.aspectId)
  store.setSideLength(synced.sideLength)
  return { width, height }
}

function resolveSizeControls(
  store: Store,
  detail: BlueprintDetail,
  values: Record<string, unknown>,
  opts: {
    recipe: NonNullable<typeof blueprintSession.pendingRecipe> | null
    session: NonNullable<typeof blueprintSession.pendingSession> | null
    restoredControls: boolean
  }
): Record<string, unknown> {
  const hasW = detail.controls.some((c) => c.id === "width")
  const hasH = detail.controls.some((c) => c.id === "height")
  if (!hasW || !hasH) return values

  const { recipe, session, restoredControls } = opts
  if (recipe) {
    applySyncedSizeFromValues(store, values, { persistToRefs: false })
    return values
  }
  if (restoredControls) {
    const synced = applySyncedSizeFromValues(store, values, {
      persistToRefs: true,
    })
    if (synced) {
      return { ...values, width: synced.width, height: synced.height }
    }
    if (session) {
      const sized = sizeFromAspectAndSide(
        session.aspectId,
        session.sideLength || SIDE_LENGTH_DEFAULT
      )
      return { ...values, ...sized }
    }
    const { width: w, height: h } = sizeFromAspectAndSide(
      studioRefs.aspectId,
      studioRefs.sideLength || SIDE_LENGTH_DEFAULT
    )
    return { ...values, width: w, height: h }
  }
  // Fresh pick: the pack's own size (SD 1.5 is 512x512), shown on the size
  // picker. Only a pack with no size defaults falls back to the global size.
  if (
    applySyncedSizeFromValues(store, values, { persistToRefs: true }) !== null
  ) {
    return values
  }
  const { width, height } = sizeFromAspectAndSide(
    studioRefs.aspectId,
    studioRefs.sideLength || SIDE_LENGTH_DEFAULT
  )
  return { ...values, width, height }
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
  let restoredControls = false
  if (recipe) {
    store.setLoraStack(lorasFromRecipe(recipe, studioRefs.loraPacks))
    const up = upscaleFromRecipe(recipe, detail.arch)
    store.setUpscaleEnabled(up.enabled)
    store.setUpscaleModelId(up.modelId)
    store.setUsduEnabled(up.usduEnabled)
    store.setUsduScale(up.usduScale)
    store.setUsduSteps(up.usduSteps)
    store.setUsduDenoise(up.usduDenoise)
  } else if (session) {
    values = overlaySessionControls(next, session, controlIds)
    studioRefs.aspectId = session.aspectId
    studioRefs.sideLength = session.sideLength
    store.setAspectId(session.aspectId)
    store.setSideLength(session.sideLength)
    restoredControls = true
  } else if (!forceDefaults && prevDetailId === detail.id) {
    // Same blueprint re-load (e.g. effect re-run) — keep live values.
    values = overlayControlValues(next, prevControlValues, controlIds)
    restoredControls = true
  } else if (!forceDefaults) {
    const stashed = blueprintSession.controlValuesByBlueprintId[detail.id]
    if (stashed) {
      values = overlayControlValues(next, stashed, controlIds)
      restoredControls = true
    }
  }
  values = resolveSizeControls(store, detail, values, {
    recipe,
    session,
    restoredControls,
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
  const message = error instanceof Error ? error.message : String(error)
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
    notifyError(`${message} Still using ${loaded.name}.`, title)
    return
  }
  store.setDetailLoad({ id, status: "failed" })
  notifyError(`${message} Press Generate to try again.`, title)
}
