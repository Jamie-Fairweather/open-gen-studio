import {
  parseGalleryRecipe,
  type Blueprint,
  type BlueprintDetail,
  type GalleryItem,
  type LoraPack,
  type LoraStackEntry,
  type MediaCategory,
} from "@/lib/host"
import { lockedSeed } from "@/lib/blueprint-helpers"
import {
  controlModelFor,
  controlNetFamily,
  controlNetModelsDir,
} from "@/lib/controlnet"
import { galleryTabFor, type GalleryTabPaging } from "@/lib/gallery-pages"
import { loraRunsOn, skippedLoraStack } from "@/lib/generate-lane"
import { helperLorasFor } from "@/lib/lora-packs"
import { layoutSupported } from "@/lib/layout"
import { editSupported, editsStartImage } from "@/lib/vary"
import type { StudioStore } from "../studio-store-types"
import {
  computeActiveDetail,
  computeActiveSelectedId,
  computeTabBlueprints,
} from "../slices/helpers"

/** Blueprints for the active studio tab. */
export function selectTabBlueprints(s: StudioStore): Blueprint[] {
  return computeTabBlueprints(s.blueprints, s.studioTab)
}

const NO_GALLERY: GalleryItem[] = []

// Per gallery array, per tab. The store swaps in a new array whenever a row changes,
// so a cached list is never stale, and other store changes (typing, progress ticks)
// get the same array back without filtering again.
const tabGalleryCache = new WeakMap<GalleryItem[], Map<string, GalleryItem[]>>()

/**
 * The gallery the active tab's rail shows: its own on a media tab, the images on Chat.
 * Null on tabs with no gallery rail, Tools included (it picks images in its own panels).
 */
export function selectRailGalleryTab(s: StudioStore): MediaCategory | null {
  return s.studioTab === "tools" ? null : galleryTabFor(s.studioTab)
}

/**
 * Gallery items for the active studio tab's rail; empty on Creator, Downloads, Tools and
 * Settings. Returns the same array until the gallery or the tab changes.
 */
export function selectTabGallery(s: StudioStore): GalleryItem[] {
  const tab = selectRailGalleryTab(s)
  if (!tab) return NO_GALLERY
  let byTab = tabGalleryCache.get(s.gallery)
  if (!byTab) {
    byTab = new Map()
    tabGalleryCache.set(s.gallery, byTab)
  }
  let items = byTab.get(tab)
  if (!items) {
    items = s.gallery.filter((item) => item.category === tab)
    byTab.set(tab, items)
  }
  return items
}

/** Paging of the gallery the active studio tab shows; null on tabs with no gallery rail. */
export function selectTabGalleryPaging(
  s: StudioStore
): GalleryTabPaging | null {
  const tab = selectRailGalleryTab(s)
  return tab ? s.galleryPaging[tab] : null
}

/**
 * How many images the active tab's gallery holds under the filter, loaded or not:
 * the rail's exact count while older pages are still on the host.
 */
export function selectTabGalleryCount(s: StudioStore): number {
  return selectTabGallery(s).length + (selectTabGalleryPaging(s)?.unloaded ?? 0)
}

/** Selected blueprint id if it exists in the tab list; otherwise the tab fallback. */
export function selectActiveSelectedId(s: StudioStore): string | null {
  return computeActiveSelectedId(selectTabBlueprints(s), s.selectedId)
}

/** Blueprint detail only when it matches the active selection. */
export function selectActiveDetail(s: StudioStore): BlueprintDetail | null {
  return computeActiveDetail(s.detail, selectActiveSelectedId(s))
}

/** Active tab blueprint row, or null when nothing is selected. */
export function selectSelected(s: StudioStore): Blueprint | null {
  const id = selectActiveSelectedId(s)
  return selectTabBlueprints(s).find((bp) => bp.id === id) ?? null
}

/** Selected gallery item on the active tab; null when the id is missing or belongs to another tab. */
export function selectPreviewItem(s: StudioStore): GalleryItem | null {
  if (!s.selectedGalleryId) return null
  return (
    selectTabGallery(s).find((item) => item.id === s.selectedGalleryId) ?? null
  )
}

/** The stage shows the live preview: following live with a frame to show. */
export function selectShowLiveStage(s: StudioStore): boolean {
  return s.followLive && Boolean(s.livePreviewSrc || s.pendingPreviewSrc)
}

/**
 * The gallery image on stage; null while the live preview shows. Following live
 * does not hide it: once the generate lands, its image is what the stage shows.
 */
export function selectStageItem(s: StudioStore): GalleryItem | null {
  return selectShowLiveStage(s) ? null : selectPreviewItem(s)
}

/** Where stepping the stage lands: the live preview, or a gallery image. */
export type StageStep = { kind: "live" } | { kind: "image"; id: string }

/**
 * The neighbour of what the stage shows, in gallery order (Live first while it
 * has a frame, then this tab's images, newest first). Null at either end of the
 * loaded rows, and when the stage shows nothing to step from.
 */
export function selectStageStep(
  s: StudioStore,
  delta: 1 | -1
): StageStep | null {
  const tab = selectTabGallery(s)
  let at = -1
  if (!selectShowLiveStage(s)) {
    at = s.selectedGalleryId
      ? tab.findIndex((item) => item.id === s.selectedGalleryId)
      : -1
    if (at < 0) return null
  }
  const next = at + delta
  if (next >= tab.length) return null
  if (next >= 0) return { kind: "image", id: tab[next]!.id }
  const hasLive = Boolean(s.livePreviewSrc || s.pendingPreviewSrc)
  return next === -1 && hasLive ? { kind: "live" } : null
}

/**
 * Whether the stage can step by `delta`. Past the last loaded image it can while
 * older pages remain, since stepping loads them.
 */
export function selectCanStepStage(s: StudioStore, delta: 1 | -1): boolean {
  if (selectStageStep(s, delta)) return true
  if (delta < 0 || !selectTabGalleryPaging(s)?.next) return false
  return selectShowLiveStage(s) || selectPreviewItem(s) !== null
}

/** True when the active blueprint exposes both width and height controls. */
export function selectHasSizeControls(s: StudioStore): boolean {
  const detail = selectActiveDetail(s)
  const controls = detail?.controls ?? []
  return (
    controls.some((c) => c.id === "width") &&
    controls.some((c) => c.id === "height")
  )
}

/** CFG from controlValues, then blueprint default, then 1. */
export function selectCfgValue(s: StudioStore): number {
  const detail = selectActiveDetail(s)
  return Number(
    s.controlValues.cfg ??
      detail?.controls?.find((c) => c.id === "cfg")?.default ??
      1
  )
}

/** Whether the active blueprint accepts LoRAs. */
export function selectSupportsLoras(s: StudioStore): boolean {
  return Boolean(selectActiveDetail(s)?.capabilities?.loras)
}

/** Architecture of the active blueprint; null when detail is stale or missing. */
export function selectActiveArch(s: StudioStore): string | null {
  return selectActiveDetail(s)?.arch ?? null
}

/**
 * The ControlNet model file a Generate on the active Blueprint uses, and the
 * picker shows (`controlModelFor`): the hand pick while it fits the
 * Blueprint's family, else the family's installed catalog default for the
 * control type; empty when nothing fits. Never a file made for another family,
 * so a pick made on another Blueprint drops away when the Blueprint changes.
 */
export function selectControlModel(s: StudioStore): string {
  const arch = selectActiveArch(s)
  return controlModelFor({
    picked: s.controlModelPick,
    pickedFamily: s.controlModelPickFamily,
    // A list of another folder (another arch's) says nothing about this one.
    installed:
      s.controlNetModelsDir === controlNetModelsDir(arch)
        ? s.controlNetModels
        : null,
    catalog: s.controlModelsCatalog,
    family: controlNetFamily(arch),
    controlType: s.controlType,
  })
}

/**
 * Whether the Studio offers Edit mode: an Image Blueprint that can edit a
 * picture from the prompt's words (`editSupported`: its arch edits, and on
 * Qwen Image it is a Blueprint made to edit).
 */
export function selectCanEdit(s: StudioStore): boolean {
  return (
    s.studioTab === "image" &&
    editSupported(selectActiveArch(s), selectActiveDetail(s)?.flowType)
  )
}

/**
 * Whether the Studio offers layout boxes: an Image Blueprint whose arch places
 * labelled things where the user draws them (`layoutSupported`, FLUX 3).
 */
export function selectCanLayout(s: StudioStore): boolean {
  return s.studioTab === "image" && layoutSupported(selectActiveArch(s))
}

/**
 * Whether the next Generate edits its start image rather than varying it: Edit
 * mode is on (or the Blueprint only edits) and the Blueprint can edit.
 */
export function selectEditing(s: StudioStore): boolean {
  return (
    s.studioTab === "image" &&
    editsStartImage({
      editMode: s.editMode,
      activeArch: selectActiveArch(s),
      flowType: selectActiveDetail(s)?.flowType,
    })
  )
}

/**
 * Architecture Prompt Tools write for: the active Image Blueprint's (the Tools pages work
 * on the Image tab's Blueprints). Falls back to the Blueprint row while its detail loads,
 * so "Auto" never guesses; null with no Blueprint at all.
 */
export function selectPromptToolsArch(s: StudioStore): string | null {
  return selectActiveArch(s) ?? selectSelected(s)?.arch ?? null
}

/**
 * LoRA stack entries whose pack runs on the active Blueprint: a variant for its arch (an
 * SDXL LoRA runs on Pony and Illustrious too), and a helper only on the Blueprints it
 * names. Empty with no arch.
 */
export function selectActiveLoraStack(s: StudioStore): LoraStackEntry[] {
  const activeArch = selectActiveArch(s)
  if (!activeArch) return []
  const detail = selectActiveDetail(s)
  return s.loraStack.filter((entry) =>
    loraRunsOn(s.loraPacks, entry, activeArch, detail)
  )
}

/** Official helper LoRAs the active Blueprint offers in its LoRA panel (see `helperLorasFor`). */
export function selectHelperLoras(s: StudioStore): LoraPack[] {
  return helperLorasFor(s.loraPacks, selectActiveDetail(s))
}

/**
 * Stack entries a generate on the active Blueprint leaves out (their pack doesn't run on
 * it): the LoRA panel names them, so they are never dropped silently.
 */
export function selectSkippedLoraStack(s: StudioStore): LoraStackEntry[] {
  return skippedLoraStack({
    activeDetail: selectActiveDetail(s),
    activeArch: selectActiveArch(s),
    loraStack: s.loraStack,
    loraPacks: s.loraPacks,
  })
}

/** Negative prompt is offered only when the blueprint supports it and CFG is above 1. */
export function selectHasNegativePrompt(s: StudioStore): boolean {
  return Boolean(
    selectActiveDetail(s)?.capabilities?.negative && selectCfgValue(s) > 1
  )
}

/** Advanced/core controls minus prompt, negative, and size sliders already owned by the aspect picker. */
export function selectAdvancedControls(
  s: StudioStore
): NonNullable<BlueprintDetail["controls"]> {
  const detail = selectActiveDetail(s)
  const hasSize = selectHasSizeControls(s)
  return (detail?.controls ?? []).filter((c) => {
    if (c.group !== "advanced" && c.group !== "core") return false
    if (c.id === "prompt" || c.id === "negative") return false
    if (hasSize && c.id === "width") return false
    if (hasSize && c.id === "height") return false
    return true
  })
}

/**
 * Seed from the selected tab gallery image's recipe (the newest image when
 * none is selected); null when missing, unparseable, or 0 (random).
 */
export function selectGallerySeed(s: StudioStore): number | null {
  const item = selectPreviewItem(s) ?? selectTabGallery(s)[0] ?? null
  const recipe = item ? parseGalleryRecipe(item) : null
  return lockedSeed(recipe?.values.seed)
}
