import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import {
  setSetting,
  type JobQueueItem,
  type JobQueueSnapshot,
  type SettingKey,
  type StudioTab,
  type ToolsHandoff,
} from "@/lib/host"
import {
  SETTING_FIRST_RUN_COMPLETE,
  SETTING_FIRST_RUN_STATE,
} from "@/lib/first-run"
import {
  DEFAULT_STUDIO_PATH,
  modeOfTab,
  SETTING_LAST_MODE,
  type AppMode,
} from "@/lib/app-mode"
import type { StudioStore } from "../studio-store-types"
import { pushStudioPath } from "../studio-router"
import {
  applySet,
  SETTING_ADVANCED_OPEN,
  SETTING_GALLERY_OPEN,
} from "./helpers"

function persistBool(key: SettingKey, value: boolean) {
  void setSetting(key, value ? "1" : "0").catch(() => {})
}

/**
 * How the stage shows a batch: one image, or every image of the batch side by side
 * (`selectShowVariationsGrid`). Single images always show alone.
 */
export type StageView = "single" | "grid"

/** The two side rails of a media page. */
export type RailId = "advanced" | "gallery"

const FRESH_CHIP_MS = 2000
let freshChipTimer: ReturnType<typeof setTimeout> | null = null

/** Chrome, rails, job-queue pulse, and Tools handoff for the studio store. */
export type UiSlice = {
  desktop: boolean
  studioTab: StudioTab
  /**
   * The mode the titlebar toggle shows, following the route (`followRoute`). Downloads
   * and Settings belong to both modes, so on them it stays what it was.
   */
  appMode: AppMode
  /** The last Studio page open (`/image`, `/tools/…`): where switching to Studio goes. */
  lastStudioPath: string
  pickerOpen: boolean
  editBlueprintId: string | null
  /**
   * True while the page holds edits that leaving it would throw away (the Creator
   * editor sets it). The studio nav asks "Discard changes?" before leaving.
   */
  unsavedEdits: boolean
  gpuVendorDialogOpen: boolean
  modelsOpen: boolean
  loraPickerOpen: boolean
  /** The user's choice for the gallery rail; `selectGalleryRailOpen` is what shows. */
  galleryOpen: boolean
  /** The user's choice for the advanced rail; `selectAdvancedRailOpen` is what shows. */
  advancedOpen: boolean
  /**
   * True while the window is too narrow for both rails beside the stage. Only the rail
   * opened last then shows; the other comes back when the window widens.
   */
  narrowWindow: boolean
  /** The rail most recently opened: the one that stays when the window is narrow. */
  lastRailOpened: RailId | null
  queueExpandOpen: boolean
  stageView: StageView
  /**
   * True once bootstrap has restored settings/session (and catalog) so the
   * startup overlay can dismiss without flashing empty defaults.
   */
  startupHydrated: boolean
  /**
   * True once startup has read settings and copied the saved session into
   * the store. Nothing writes the session, and no Blueprint detail is
   * applied, before this, so launch cannot overwrite the saved session.
   */
  sessionLoaded: boolean
  /**
   * True while FirstRunOverlay is covering the studio. Startup waits for
   * this when first-run is required so the core UI never flashes.
   */
  firstRunCoverReady: boolean
  /**
   * The saved first-run flag: the only gate for the first-run wizard. `null` until
   * startup has read settings, so nothing decides on a guess.
   */
  firstRunComplete: boolean | null
  /** Bumps on successful enqueue — prompt bar expose feedback. */
  queuePulseToken: number
  /** Job id that just landed on the lane (chip entrance). */
  lastQueuedJobId: string | null
  toolsHandoff: ToolsHandoff | null
  /**
   * The whole GPU queue, Jobs Chat queued included: the Job rail lists every Job and
   * reorders by place in it. The generate lane skips Chat's (`onImageLane`), so the
   * stage never shows them.
   */
  jobQueue: JobQueueItem[]
  /** `seq` of the newest host queue snapshot shown; `receiveJobQueue` drops older ones. */
  jobQueueSeq: number
  navigateTab: (tab: StudioTab) => void
  /** Pulse chrome after a successful enqueue. */
  acknowledgeQueuedJob: (jobId: string) => void
  setDesktop: Dispatch<SetStateAction<boolean>>
  setStudioTab: Dispatch<SetStateAction<StudioTab>>
  /**
   * The route changed to `path` (tab `tab`): set the tab, and the mode and last Studio
   * page from it. Every page change goes through here, hand-offs included, so the toggle
   * always matches the page. Once startup has read the settings, a change of mode is
   * saved (`SETTING_LAST_MODE`), so the next launch can open where the app was left.
   */
  followRoute: (tab: StudioTab, path: string) => void
  setPickerOpen: Dispatch<SetStateAction<boolean>>
  setEditBlueprintId: Dispatch<SetStateAction<string | null>>
  setUnsavedEdits: Dispatch<SetStateAction<boolean>>
  setGpuVendorDialogOpen: Dispatch<SetStateAction<boolean>>
  setModelsOpen: Dispatch<SetStateAction<boolean>>
  setLoraPickerOpen: Dispatch<SetStateAction<boolean>>
  setGalleryOpen: Dispatch<SetStateAction<boolean>>
  setAdvancedOpen: Dispatch<SetStateAction<boolean>>
  setNarrowWindow: (narrow: boolean) => void
  setQueueExpandOpen: Dispatch<SetStateAction<boolean>>
  setStageView: Dispatch<SetStateAction<StageView>>
  setStartupHydrated: Dispatch<SetStateAction<boolean>>
  setSessionLoaded: Dispatch<SetStateAction<boolean>>
  setFirstRunCoverReady: Dispatch<SetStateAction<boolean>>
  setFirstRunComplete: Dispatch<SetStateAction<boolean | null>>
  /** Finish first-run for good: save the flag and drop the wizard's saved progress. */
  markFirstRunComplete: () => Promise<void>
  setToolsHandoff: Dispatch<SetStateAction<ToolsHandoff | null>>
  setJobQueue: Dispatch<SetStateAction<JobQueueItem[]>>
  /**
   * Show a host queue snapshot unless a newer one is already shown (the `jobs://queue`
   * event and a command's returned snapshot can arrive in either order). Returns whether
   * it was applied.
   */
  receiveJobQueue: (snap: JobQueueSnapshot) => boolean
  /** Read and clear handoff (call once on tool page mount). */
  consumeToolsHandoff: () => ToolsHandoff | null
  openImageToPrompt: (handoff?: ToolsHandoff) => void
  openPromptEnhancer: (handoff?: ToolsHandoff) => void
}

/** Zustand slice: chrome, rails, job-queue pulse, and Tools handoff navigation. */
export const createUiSlice: StateCreator<StudioStore, [], [], UiSlice> = (
  set,
  get
) => ({
  // Server + hydration assume desktop (Tauri-first) so SSR HTML matches the shell;
  // bootstrap flips this after hydrate when running outside Tauri.
  desktop: true,
  studioTab: "image",
  appMode: "studio",
  lastStudioPath: DEFAULT_STUDIO_PATH,
  pickerOpen: false,
  editBlueprintId: null,
  unsavedEdits: false,
  gpuVendorDialogOpen: false,
  modelsOpen: false,
  loraPickerOpen: false,
  galleryOpen: false,
  advancedOpen: false,
  narrowWindow: false,
  lastRailOpened: null,
  queueExpandOpen: false,
  stageView: "single",
  startupHydrated: false,
  sessionLoaded: false,
  firstRunCoverReady: false,
  firstRunComplete: null,
  queuePulseToken: 0,
  lastQueuedJobId: null,
  toolsHandoff: null,
  jobQueue: [],
  jobQueueSeq: 0,

  acknowledgeQueuedJob: (jobId) => {
    if (freshChipTimer) clearTimeout(freshChipTimer)
    set((s) => ({
      queuePulseToken: s.queuePulseToken + 1,
      lastQueuedJobId: jobId,
    }))
    freshChipTimer = setTimeout(() => {
      freshChipTimer = null
      set((s) => (s.lastQueuedJobId === jobId ? { lastQueuedJobId: null } : {}))
    }, FRESH_CHIP_MS)
  },

  navigateTab: (tab) => {
    pushStudioPath(`/${tab}`)
  },

  setDesktop: (next) => set((s) => ({ desktop: applySet(s.desktop, next) })),
  setStudioTab: (next) =>
    set((s) => ({ studioTab: applySet(s.studioTab, next) })),
  followRoute: (tab, path) => {
    const mode = modeOfTab(tab)
    const s = get()
    // Remember the mode for Start in's "Where I left off". Not before startup has read
    // the settings: the page the app opens on first is not where the user was.
    if (mode !== null && mode !== s.appMode && s.sessionLoaded) {
      void setSetting(SETTING_LAST_MODE, mode).catch(() => {})
    }
    if (mode === "studio") {
      set({ studioTab: tab, appMode: mode, lastStudioPath: path })
    } else if (mode === "chat") {
      set({ studioTab: tab, appMode: mode })
    } else {
      set({ studioTab: tab })
    }
  },
  setPickerOpen: (next) =>
    set((s) => ({ pickerOpen: applySet(s.pickerOpen, next) })),
  setEditBlueprintId: (next) =>
    set((s) => ({ editBlueprintId: applySet(s.editBlueprintId, next) })),
  setUnsavedEdits: (next) =>
    set((s) => ({ unsavedEdits: applySet(s.unsavedEdits, next) })),
  setGpuVendorDialogOpen: (next) =>
    set((s) => ({
      gpuVendorDialogOpen: applySet(s.gpuVendorDialogOpen, next),
    })),
  setModelsOpen: (next) =>
    set((s) => ({ modelsOpen: applySet(s.modelsOpen, next) })),
  setLoraPickerOpen: (next) =>
    set((s) => ({ loraPickerOpen: applySet(s.loraPickerOpen, next) })),
  setGalleryOpen: (next) =>
    set((s) => {
      const galleryOpen = applySet(s.galleryOpen, next)
      persistBool(SETTING_GALLERY_OPEN, galleryOpen)
      return galleryOpen
        ? { galleryOpen, lastRailOpened: "gallery" }
        : { galleryOpen }
    }),
  setAdvancedOpen: (next) =>
    set((s) => {
      const advancedOpen = applySet(s.advancedOpen, next)
      persistBool(SETTING_ADVANCED_OPEN, advancedOpen)
      return advancedOpen
        ? { advancedOpen, lastRailOpened: "advanced" }
        : { advancedOpen }
    }),
  setNarrowWindow: (narrowWindow) => set({ narrowWindow }),
  setQueueExpandOpen: (next) =>
    set((s) => ({ queueExpandOpen: applySet(s.queueExpandOpen, next) })),
  setStageView: (next) =>
    set((s) => ({ stageView: applySet(s.stageView, next) })),

  setStartupHydrated: (next) =>
    set((s) => ({ startupHydrated: applySet(s.startupHydrated, next) })),
  setSessionLoaded: (next) =>
    set((s) => ({ sessionLoaded: applySet(s.sessionLoaded, next) })),
  setFirstRunCoverReady: (next) =>
    set((s) => ({
      firstRunCoverReady: applySet(s.firstRunCoverReady, next),
    })),

  setFirstRunComplete: (next) =>
    set((s) => ({ firstRunComplete: applySet(s.firstRunComplete, next) })),
  markFirstRunComplete: async () => {
    set({ firstRunComplete: true })
    // Flag first: if only it saves, the next launch still skips the wizard.
    await setSetting(SETTING_FIRST_RUN_COMPLETE, "1").catch(() => {})
    await setSetting(SETTING_FIRST_RUN_STATE, "").catch(() => {})
  },

  setToolsHandoff: (next) =>
    set((s) => ({ toolsHandoff: applySet(s.toolsHandoff, next) })),

  setJobQueue: (next) => set((s) => ({ jobQueue: applySet(s.jobQueue, next) })),

  receiveJobQueue: (snap) => {
    if (snap.seq < get().jobQueueSeq) return false
    set({ jobQueue: snap.items, jobQueueSeq: snap.seq })
    return true
  },

  consumeToolsHandoff: () => {
    const current = get().toolsHandoff
    if (current) set({ toolsHandoff: null })
    return current
  },

  openImageToPrompt: (handoff) => {
    if (handoff) set({ toolsHandoff: handoff })
    pushStudioPath("/tools/image-to-prompt")
  },

  openPromptEnhancer: (handoff) => {
    if (handoff?.prompt != null) {
      // Apply now: the panel may already be showing, and it reads handoffs only when it
      // mounts.
      get().seedPromptEnhance(handoff.prompt)
    } else if (handoff) {
      set({ toolsHandoff: handoff })
    }
    pushStudioPath("/tools/prompt-enhancer")
  },
})
