import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import {
  deleteUserLora as hostDeleteUserLora,
  listBlueprints as hostListBlueprints,
  listLoras as hostListLoras,
  type Blueprint,
  type BlueprintDetail,
  type LoraPack,
  type UpscaleModelInfo,
} from "@/lib/host"
import { isInstalled } from "@/lib/blueprint-helpers"
import {
  persistPreferredBlueprint,
  pickBlueprint,
} from "@/lib/blueprint-session/pick"
import { notifyHostError } from "@/lib/host-error"
import type { StudioStore } from "../studio-store-types"
import { studioRefs } from "../studio-refs"
import { applySet } from "./helpers"

/**
 * A Blueprint detail that has not landed yet: still loading, or failed. Until
 * it lands, the store's controls belong to another Blueprint (or none).
 */
export type DetailLoad = { id: string; status: "loading" | "failed" }

/** Catalog + selection state for the studio store. */
export type CatalogSlice = {
  blueprints: Blueprint[]
  blueprintsLoaded: boolean
  /** Why the last Catalog load failed; null once a load succeeds. */
  blueprintsError: string | null
  selectedId: string | null
  detail: BlueprintDetail | null
  /**
   * Bumped by `selectBlueprint` and `retryDetailLoad` so the bootstrap
   * detail-load effect re-runs even when the selected id is unchanged.
   */
  detailReloadToken: number
  /** Detail load in flight or failed; null once the loaded detail is current. */
  detailLoad: DetailLoad | null
  loraPacks: LoraPack[]
  upscaleModels: UpscaleModelInfo[]
  usduReady: boolean
  sizesProbing: boolean
  selectBlueprint: (id: string) => void
  /** Load the active Blueprint's detail again (after a failed load), keeping its controls. */
  retryDetailLoad: () => void
  /** Reload the Catalog; a failure shows a toast (and is kept in `blueprintsError`). */
  refreshBlueprints: () => Promise<void>
  /** Reload the Catalog and report success; a failure is kept in `blueprintsError`, no toast. */
  reloadBlueprints: () => Promise<boolean>
  setBlueprints: Dispatch<SetStateAction<Blueprint[]>>
  setSelectedId: Dispatch<SetStateAction<string | null>>
  setLoraPacks: Dispatch<SetStateAction<LoraPack[]>>
  setDetail: Dispatch<SetStateAction<BlueprintDetail | null>>
  setDetailLoad: Dispatch<SetStateAction<DetailLoad | null>>
  setBlueprintsLoaded: Dispatch<SetStateAction<boolean>>
  setBlueprintsError: Dispatch<SetStateAction<string | null>>
  setUpscaleModels: Dispatch<SetStateAction<UpscaleModelInfo[]>>
  setUsduReady: Dispatch<SetStateAction<boolean>>
  setSizesProbing: Dispatch<SetStateAction<boolean>>
  /** Opens the Creator tab pre-loaded to edit an existing blueprint. */
  openCreatorEdit: (id: string) => void
  listLoras: typeof hostListLoras
  listBlueprints: typeof hostListBlueprints
  deleteUserLora: typeof hostDeleteUserLora
  isInstalled: typeof isInstalled
}

/** Zustand slice: blueprint catalog, LoRA packs, upscalers, and Creator edit navigation. */
export const createCatalogSlice: StateCreator<
  StudioStore,
  [],
  [],
  CatalogSlice
> = (set, get) => ({
  blueprints: [],
  blueprintsLoaded: false,
  blueprintsError: null,
  selectedId: null,
  detail: null,
  detailReloadToken: 0,
  detailLoad: null,
  loraPacks: [],
  upscaleModels: [],
  usduReady: false,
  sizesProbing: false,

  selectBlueprint: (id) => {
    pickBlueprint(id)
    persistPreferredBlueprint(id)
    set((s) => ({
      selectedId: id,
      // Bump so the detail-load effect re-runs even when id is unchanged.
      detailReloadToken: s.detailReloadToken + 1,
    }))
  },

  retryDetailLoad: () =>
    set((s) => ({ detailReloadToken: s.detailReloadToken + 1 })),

  refreshBlueprints: async () => {
    if (await get().reloadBlueprints()) return
    const error = get().blueprintsError
    if (error) notifyHostError(error, "Couldn't load Blueprints")
  },

  reloadBlueprints: async () => {
    try {
      const bps = await hostListBlueprints()
      set({ blueprints: bps, blueprintsLoaded: true, blueprintsError: null })
      return true
    } catch (e) {
      set({ blueprintsError: e instanceof Error ? e.message : String(e) })
      return false
    }
  },

  setBlueprints: (next) =>
    set((s) => ({ blueprints: applySet(s.blueprints, next) })),

  setSelectedId: (next) =>
    set((s) => ({ selectedId: applySet(s.selectedId, next) })),

  setLoraPacks: (next) =>
    set((s) => {
      const loraPacks = applySet(s.loraPacks, next)
      studioRefs.loraPacks = loraPacks
      return { loraPacks }
    }),

  setDetail: (next) => set((s) => ({ detail: applySet(s.detail, next) })),

  setDetailLoad: (next) =>
    set((s) => ({ detailLoad: applySet(s.detailLoad, next) })),

  setBlueprintsLoaded: (next) =>
    set((s) => ({ blueprintsLoaded: applySet(s.blueprintsLoaded, next) })),

  setBlueprintsError: (next) =>
    set((s) => ({ blueprintsError: applySet(s.blueprintsError, next) })),

  setUpscaleModels: (next) =>
    set((s) => ({ upscaleModels: applySet(s.upscaleModels, next) })),

  setUsduReady: (next) =>
    set((s) => ({ usduReady: applySet(s.usduReady, next) })),

  setSizesProbing: (next) =>
    set((s) => ({ sizesProbing: applySet(s.sizesProbing, next) })),

  openCreatorEdit: (id) => {
    get().setEditBlueprintId(id)
    studioRefs.pushPath(`/creator?edit=${id}`)
  },

  listLoras: hostListLoras,
  listBlueprints: hostListBlueprints,
  deleteUserLora: hostDeleteUserLora,
  isInstalled,
})
