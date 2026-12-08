import type { AppRouterInstance } from "next/dist/shared/lib/app-router-context.shared-runtime"
import {
  comfyuiStatus,
  detectGpu,
  getBlueprint,
  listBlueprints,
  listDownloads,
  listJobs,
  listLoras,
  listRuntimes,
  listSettings,
  listUpscalers,
  setSetting,
  usduNodeReady,
  type Blueprint,
  type BlueprintDetail,
  type GalleryItem,
  type LoraPack,
  type LoraStackEntry,
  type RuntimeInstall,
  type UpscaleModelInfo,
} from "@/lib/host"
import {
  resolveFirstRunComplete,
  SETTING_FIRST_RUN_COMPLETE,
} from "@/lib/first-run"
import {
  defaultUpscaleModelId,
  pickDefaultBlueprintId,
} from "@/lib/blueprint-helpers"
import {
  CHAT_PATH,
  launchMode,
  parseLastMode,
  SETTING_LAST_MODE,
  SETTING_START_IN,
  type AppMode,
} from "@/lib/app-mode"
import { chatEnabled } from "@/lib/chat/flag"
import { parseChatSession, SETTING_CHAT_SESSION } from "@/lib/chat/session"
import { listGalleryFirstPages } from "@/lib/gallery-pages"
import { unfinishedJobs } from "@/lib/download-snapshot"
import { notifyHostError } from "@/lib/host-error"
import { notifyInfo } from "@/lib/notify"
import { EMPTY_DOWNLOAD_SNAPSHOT } from "@/components/studio/slices/downloads"
import { offerComfyUpdate } from "@/components/studio/bootstrap/comfy-update-offer"
import {
  SETTING_ADVANCED_OPEN,
  SETTING_GALLERY_OPEN,
  SETTING_GPU_VENDOR,
  SETTING_SELECTED_BLUEPRINT,
  SETTING_STUDIO_SESSION,
} from "@/components/studio/slices/helpers"
import {
  isKnownToolsPath,
  parseStudioSession,
  resolveSessionUpscaleModelId,
} from "@/components/studio/slices/session-persist"
import { useStudioStore } from "@/components/studio/store"
import { applyLoadedBlueprintDetail } from "@/components/studio/bootstrap/apply-detail"
import { blueprintSession } from "@/lib/blueprint-session/state"
import { persistPreferredBlueprint } from "@/lib/blueprint-session/pick"
import { fallbackForMissingBlueprint } from "@/lib/retired-blueprints"
import { dropGoneLoras, goneLorasNote } from "@/lib/retired-loras"

/**
 * LoRA/upscale catalog hydrate finished (or failed) during the startup load. Only the
 * splash gate reads it, so it stays here rather than in the store.
 */
let startupCatalogReady = false

/** Mark the startup catalog hydrate done or not; tests use it to set up the splash gate. */
export function setStartupCatalogReady(ready: boolean): void {
  startupCatalogReady = ready
}

/** Dismiss-gate for the splash: session + catalog must be applied first. */
export function tryMarkStartupHydrated() {
  const s = useStudioStore.getState()
  if (s.startupHydrated) return
  if (!s.blueprintsLoaded || !s.galleryLoaded) return
  if (!startupCatalogReady) return
  if (blueprintSession.suppressImagePersist) return
  s.setStartupHydrated(true)
}

type Store = ReturnType<typeof useStudioStore.getState>
type StudioSession = NonNullable<ReturnType<typeof parseStudioSession>>

/**
 * The mode launch opens in: Chat when Chat is on, setup is done, and Settings → Start in
 * says Chat, or says "Where I left off" (the default) and the app was closed in Chat. Setup
 * not done yet means the wizard covers the app; when it finishes it opens the mode it
 * picked itself. Installs from before Chat saved no mode, so they open in Studio.
 */
function launchModeOf(settings: Record<string, string>): AppMode {
  return launchMode({
    chatOn: chatEnabled(),
    setupDone: settings[SETTING_FIRST_RUN_COMPLETE] === "1",
    startIn: settings[SETTING_START_IN],
    lastMode: settings[SETTING_LAST_MODE],
  })
}

/** Start the bootstrap detail prefetch for `id`, unless one for it is already out. */
function ensureDetailPrefetch(id: string | null) {
  if (!id) return
  if (blueprintSession.detailPrefetch?.id === id) return
  const promise = getBlueprint(id)
  // Started before the Catalog is in, so `id` may name a Blueprint that is gone (an update
  // retired it, or the user deleted it). Whoever awaits the prefetch still sees the error;
  // one nobody awaits must not surface as an unhandled rejection.
  promise.catch(() => {})
  blueprintSession.detailPrefetch = { id, promise }
}

/**
 * Put a restored session's LoRA stack back without the packs the library no longer lists
 * (an update retired them, like the Official age slider, or the user deleted them), and
 * say which were left out. The session then saves the shorter stack, so the notice shows
 * once.
 */
function restoreSessionLoras(
  s: Store,
  stack: LoraStackEntry[],
  packs: LoraPack[]
) {
  const { kept, gone } = dropGoneLoras(stack, packs)
  s.setLoraStack(kept)
  if (gone.length > 0) {
    notifyInfo("LoRAs left out", goneLorasNote(gone), "lora-retired")
  }
}

/** Fetch a Blueprint detail, reusing the bootstrap prefetch when it is for `id`. */
function fetchDetail(id: string): Promise<BlueprintDetail> {
  const prefetch = blueprintSession.detailPrefetch
  return prefetch?.id === id ? prefetch.promise : getBlueprint(id)
}

/**
 * Copy a restored session's page fields into the store; controls wait for detail.
 * A Prompt Tools panel keeps the job it was waiting on, and is shown busy (or with
 * the job's result) again once the host's job rows say where that job is.
 */
function restoreSessionFields(s: Store, session: StudioSession) {
  s.setPrompt(session.prompt)
  // The saved size is the user's: Blueprint loads from here on keep it.
  s.setAspectId(session.aspectId)
  s.setSideLength(session.sideLength)
  s.setSizeChosen(true)
  s.setUpscaleEnabled(session.upscaleEnabled)
  s.setUsduEnabled(session.usduEnabled)
  s.setUsduScale(session.usduScale)
  s.setUsduSteps(session.usduSteps)
  s.setUsduDenoise(session.usduDenoise)
  s.setBatchCount(session.batchCount)
  s.setVaryStrength(session.varyStrength)
  s.setEditMode(session.editMode)
  s.setLayoutBoxes(session.layoutBoxes)
  // The size was saved already fitted to it (and to its outpaint).
  if (session.startImage)
    s.setStartImage({ ...session.startImage, fitted: true })
  s.setImageToPrompt((prev) => ({
    ...prev,
    ...session.imageToPrompt,
    busy: false,
    cancelling: false,
    status: null,
    error: null,
  }))
  s.setPromptEnhance((prev) => ({
    ...prev,
    ...session.promptEnhance,
    busy: false,
    cancelling: false,
    status: null,
    error: null,
  }))
  if (session.imageToPrompt.jobId || session.promptEnhance.jobId) {
    void listJobs()
      .then((jobs) => s.restoreToolJobs(jobs))
      .catch(() => {})
  }
}

/**
 * Merge the restored session into its Blueprint's detail, or drop it when
 * that Blueprint is gone. The detail-load effect usually merges it first; this
 * covers routes that load no Blueprint, so the image-persist gate and the
 * splash never wait on a merge that cannot happen.
 */
async function settlePendingSession(
  bps: Blueprint[],
  selected: string | null
): Promise<void> {
  const pending = blueprintSession.pendingSession
  if (!pending) return
  const target = pending.blueprintId ?? selected
  if (target && bps.some((bp) => bp.id === target)) {
    // A failed load drops the session below; the detail-load effect reports
    // the error when its page needs that Blueprint.
    const detail = await fetchDetail(target).catch(() => null)
    if (detail && blueprintSession.pendingSession === pending) {
      applyLoadedBlueprintDetail(detail)
      return
    }
  }
  if (blueprintSession.pendingSession === pending) {
    blueprintSession.pendingSession = null
    blueprintSession.suppressImagePersist = false
  }
}

/** Tiered initial load: settings/blueprints/gallery first, catalog second, GPU/downloads async. */
export async function runStartupLoad(
  router: AppRouterInstance,
  getStore: () => Store = () => useStudioStore.getState()
) {
  startupCatalogReady = false

  let session: StudioSession | null = null
  // Set once the LoRA list is in (an empty list counts), so whichever of it and the
  // saved session arrives second puts the saved stack back.
  let lorasLoaded = false

  const applyGallerySelection = (items: GalleryItem[]) => {
    if (!session) return
    const wanted = session.selectedGalleryId
    const followLive = session.followLive
    if (wanted && items.some((item) => item.id === wanted)) {
      useStudioStore.setState({ selectedGalleryId: wanted, followLive })
      return
    }
    useStudioStore.setState({ selectedGalleryId: null, followLive: true })
    // Only each tab's newest page is loaded: an older saved selection is fetched page
    // by page, and applied only if the user has not picked something in the meantime.
    const paging = getStore().galleryPaging
    if (!wanted || !Object.values(paging).some((tab) => tab.next)) return
    // A page that fails to load has already said so; anything else lands in the catch.
    getStore()
      .loadGalleryUntil(wanted)
      .then((found) => {
        const s = getStore()
        if (found && s.selectedGalleryId === null && s.followLive) {
          useStudioStore.setState({ selectedGalleryId: wanted, followLive })
        }
      })
      .catch((e: unknown) =>
        notifyHostError(e, "Couldn't reopen the image you had selected")
      )
  }

  // Everything the session gates depend on is set in this one synchronous
  // block, before any await, and `sessionLoaded` last: until then nothing
  // writes the session and no Blueprint detail is applied.
  const settingsP = listSettings().then((settings) => {
    const preferred = settings[SETTING_SELECTED_BLUEPRINT]?.trim() || null
    const restored = parseStudioSession(settings[SETTING_STUDIO_SESSION])
    session = restored
    blueprintSession.preferredBlueprintId = preferred
    blueprintSession.pendingSession = restored
    blueprintSession.suppressImagePersist = restored !== null
    ensureDetailPrefetch(preferred)

    const s = getStore()
    // Gallery last: on a window too narrow for both rails, the rail opened last shows.
    if (settings[SETTING_ADVANCED_OPEN] === "1") s.setAdvancedOpen(true)
    if (settings[SETTING_GALLERY_OPEN] === "1") s.setGalleryOpen(true)
    if (restored) {
      restoreSessionFields(s, restored)
      // Catalogs that arrived first: their own handlers saw no session yet.
      const live = getStore()
      if (live.galleryLoaded) applyGallerySelection(live.gallery)
      if (lorasLoaded) {
        restoreSessionLoras(live, restored.loraStack, live.loraPacks)
      }
      if (live.upscaleModels.length > 0) {
        const knownUpscaleIds = new Set(live.upscaleModels.map((u) => u.id))
        live.setUpscaleModelId(
          resolveSessionUpscaleModelId(
            restored.upscaleModelId,
            knownUpscaleIds,
            defaultUpscaleModelId(live.upscaleModels)
          )
        )
      }
    }
    const toolsPath =
      restored && isKnownToolsPath(restored.toolsPath)
        ? restored.toolsPath
        : null
    // Studio's last page, before anything saves the session again: it is what the next
    // save keeps as the Tools page, and where switching to Studio goes from Chat.
    if (toolsPath) useStudioStore.setState({ lastStudioPath: toolsPath })
    if (chatEnabled()) {
      // The open thread and every draft; restoreChatSession says nothing of what is gone.
      void s
        .restoreChatSession(parseChatSession(settings[SETTING_CHAT_SESSION]))
        .catch(() => {})
    }
    const mode = launchModeOf(settings)
    // Start in forced a mode other than the one the app was left in: that is the mode it
    // is in now, so "Where I left off" picked later doesn't reopen an older one. (Changing
    // mode later saves it in `followRoute`.)
    if (
      chatEnabled() &&
      settings[SETTING_FIRST_RUN_COMPLETE] === "1" &&
      mode !== parseLastMode(settings[SETTING_LAST_MODE])
    ) {
      void setSetting(SETTING_LAST_MODE, mode).catch(() => {})
    }
    if (mode === "chat") {
      router.replace(CHAT_PATH)
    } else if (toolsPath) {
      router.replace(toolsPath)
    }
    s.setSessionLoaded(true)
    return settings
  })

  const tokensP = settingsP.then(async () => {
    await getStore().refreshProviderTokenStatus()
    const s = getStore()
    s.setHfToken("")
    s.setHfTokenDirty(false)
    s.setCivitaiToken("")
    s.setCivitaiTokenDirty(false)
  })

  const blueprintsP = listBlueprints().then(
    (bps) => {
      const s = getStore()
      s.setBlueprints(bps)
      s.setBlueprintsError(null)
      s.setBlueprintsLoaded(true)
      return bps
    },
    (e: unknown) => {
      // Kept for the first-run Blueprint step, which shows it with Retry.
      getStore().setBlueprintsError(e instanceof Error ? e.message : String(e))
      throw e
    }
  )

  // Select once both are in, so the preferred id and session exist first.
  const selectionP = Promise.all([settingsP, blueprintsP]).then(([, bps]) => {
    const preferred = blueprintSession.preferredBlueprintId
    const missing = getStore().selectedId
      ? null
      : fallbackForMissingBlueprint(bps, preferred)
    if (missing) {
      // The saved Blueprint is gone: select its successor (or the default), say so once,
      // and save the new pick so the notice doesn't come back every launch.
      getStore().setSelectedId(missing.id)
      if (missing.id) {
        blueprintSession.preferredBlueprintId = missing.id
        persistPreferredBlueprint(missing.id)
      }
      const nextName = bps.find((bp) => bp.id === missing.id)?.name
      notifyInfo(
        `${missing.missingName} isn't available any more`,
        nextName
          ? `It was removed in an update, so ${nextName} is selected instead.`
          : "It was removed in an update. Pick another Blueprint to continue.",
        "blueprint-retired"
      )
    } else {
      getStore().setSelectedId((prev) =>
        pickDefaultBlueprintId(bps, prev ?? preferred)
      )
    }
    const selected = getStore().selectedId
    ensureDetailPrefetch(selected)
    return { bps, selected }
  })

  const galleryP = listGalleryFirstPages(getStore().galleryFilter).then(
    ({ items, paging }) => {
      const s = getStore()
      s.setGallery(items)
      s.setGalleryPaging(paging)
      s.setGalleryLoaded(true)
      applyGallerySelection(items)
      tryMarkStartupHydrated()
      return items
    }
  )

  const lorasP = listLoras().then((loras) => {
    const s = getStore()
    s.setLoraPacks(loras)
    lorasLoaded = true
    if (session) restoreSessionLoras(s, session.loraStack, loras)
    return loras
  })

  const upscalersP = listUpscalers()
    .catch(() => [] as UpscaleModelInfo[])
    .then((upscalers) => {
      const s = getStore()
      s.setUpscaleModels(upscalers)
      const machineDefault = defaultUpscaleModelId(upscalers)
      if (session) {
        const knownUpscaleIds = new Set(upscalers.map((u) => u.id))
        s.setUpscaleModelId(
          resolveSessionUpscaleModelId(
            session.upscaleModelId,
            knownUpscaleIds,
            machineDefault
          )
        )
      } else {
        // No saved session (yet): Refine starts on this machine's default,
        // SeedVR2 where the card runs it. A session read later still wins.
        s.setUpscaleModelId(machineDefault)
      }
      return upscalers
    })

  const usduP = usduNodeReady()
    .catch(() => false)
    .then((usdu) => {
      getStore().setUsduReady(usdu)
      return usdu
    })

  const runtimesP = listRuntimes().then((rts) => {
    getStore().setRuntimes(rts)
    return rts
  })

  // First-run gate: the saved flag decides. Installs from before the flag existed are
  // judged once from what is installed, and the flag is saved for next time.
  Promise.all([
    settingsP.catch(() => null),
    blueprintsP.catch(() => [] as Blueprint[]),
    runtimesP.catch(() => [] as RuntimeInstall[]),
  ])
    .then(([settings, bps, rts]) => {
      const { complete, migrate } = resolveFirstRunComplete({
        settings,
        runtimes: rts,
        blueprints: bps,
      })
      getStore().setFirstRunComplete(complete)
      if (migrate) {
        // Best effort: an older install is judged again next launch if this fails.
        void setSetting(SETTING_FIRST_RUN_COMPLETE, "1").catch(() => {})
      }
    })
    .catch((e: unknown) =>
      notifyHostError(e, "Couldn't check whether setup is finished")
    )

  comfyuiStatus().then(
    (status) => {
      getStore().setComfyHealthy(status.healthy)
    },
    (e: unknown) => {
      getStore().setComfyHealthy(false)
      notifyHostError(e, "Couldn't check ComfyUI")
    }
  )

  // Tier D: GPU + downloads — apply when ready, never block Tier A.
  detectGpu()
    .then(async (gpuInfo) => {
      const s = getStore()
      s.setGpu(gpuInfo)
      const settings = await settingsP.catch(() => null)
      if (!settings) return
      const savedVendor = settings[SETTING_GPU_VENDOR]?.trim() || ""
      // No pick needed (one vendor, or an iGPU next to a discrete card): save the vendor
      // detection chose. Two discrete vendors: FirstRunOverlay owns the first-run pick.
      if (
        gpuInfo.available &&
        gpuInfo.vendor &&
        !gpuInfo.needsVendorChoice &&
        !savedVendor
      ) {
        // Best effort: the install falls back to detection when nothing is saved.
        void setSetting(SETTING_GPU_VENDOR, gpuInfo.vendor).catch(() => {})
      }
    })
    // `gpu` stays null, so the first-run wizard and the ComfyUI install each detect
    // again before they decide whether to ask which GPU to use.
    .catch((e: unknown) => notifyHostError(e, "Couldn't detect your GPU"))

  Promise.all([runtimesP, listDownloads().catch(() => EMPTY_DOWNLOAD_SNAPSHOT)])
    .then(([rts, snap]) => {
      const s = getStore()
      s.setDownloadSnapshot(snap)
      const runtimeJob = unfinishedJobs(snap).find((j) => j.kind === "runtime")
      const installingDb = rts.some(
        (r) => r.engine === "comfyui" && r.installState === "installing"
      )
      const installing = installingDb || runtimeJob != null
      s.setRuntimeBusy(installing)
      if (installing) {
        const ver =
          rts.find((r) => r.engine === "comfyui")?.version?.trim() ||
          runtimeJob?.title?.match(/ComfyUI\s+(v[\d.]+)/i)?.[1] ||
          ""
        s.setRuntimeMessage("Installing ComfyUI in the background…")
        notifyInfo(
          "Installing Runtime",
          ver ? `Installing ComfyUI ${ver}` : "Installing ComfyUI…",
          "runtime-install"
        )
        return
      }
      // Warm the runtime on launch so Generate isn't the first cold start.
      s.maybeAutoStartComfy()
      // A working ComfyUI this release wants replaced: ask, never download by itself.
      return offerComfyUpdate(() => {
        // Explains its own failures (GPU not chosen, not enough space, …).
        void getStore()
          .handleInstallComfy()
          .catch(() => {})
      })
    })
    // The runtime list is the one input here without a fallback.
    .catch((e: unknown) =>
      notifyHostError(e, "Couldn't read the ComfyUI install")
    )

  // Surface Tier A failures; later tiers notify independently.
  const [{ bps, selected }] = await Promise.all([
    selectionP,
    settingsP,
    tokensP,
    blueprintsP,
    galleryP,
  ])
  const settledP = settlePendingSession(bps, selected)
  // Catalog (LoRAs/upscalers) is part of restored session — hold overlay.
  await Promise.all([lorasP, upscalersP, usduP]).catch((e) => {
    notifyHostError(e, "Couldn't load LoRAs and upscalers")
  })
  await settledP
  startupCatalogReady = true
  tryMarkStartupHydrated()
  void runtimesP.catch(() => {})
}

/** Run the tiered startup load; on failure still dismiss the splash and pick a default blueprint. */
export async function runStartupLoadSafe(
  router: AppRouterInstance,
  getStore: () => Store = () => useStudioStore.getState()
) {
  try {
    await runStartupLoad(router, getStore)
  } catch (e) {
    const s = getStore()
    s.setSizesProbing(false)
    s.setBlueprintsLoaded(true)
    s.setGalleryLoaded(true)
    blueprintSession.pendingSession = null
    blueprintSession.suppressImagePersist = false
    // Settings may never have been read; let edits from here on save and
    // the detail-load effect run, as when there was nothing to restore.
    s.setSessionLoaded(true)
    startupCatalogReady = true
    // Settings may have failed before selection — still pick a default.
    const live = getStore()
    if (!live.selectedId && live.blueprints.length > 0) {
      const nextId = pickDefaultBlueprintId(
        live.blueprints,
        blueprintSession.preferredBlueprintId
      )
      live.setSelectedId(nextId)
      ensureDetailPrefetch(nextId)
    }
    tryMarkStartupHydrated()
    notifyHostError(e, "Couldn't finish loading the app")
  }
}
