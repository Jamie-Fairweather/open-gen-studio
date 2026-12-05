import type { StateCreator } from "zustand"
import { parseLayoutBoxes, type LayoutBox } from "@/lib/layout"
import type { StudioStore } from "../studio-store-types"
import { schedulePersistImageSession } from "./session-persist"

/**
 * Layout boxes for the studio store: labelled boxes the next Generate places
 * things in, on Blueprints whose arch reads a layout (`layoutSupported`).
 * Saved with the session, and restored by "Reuse all settings".
 */
export type LayoutSlice = {
  /** The boxes, background first and foreground last; empty for none. */
  layoutBoxes: LayoutBox[]
  /** Replace the boxes. Each is fitted into the image; past the limit are dropped. */
  setLayoutBoxes: (boxes: readonly LayoutBox[]) => void
  /** The layout editor is open. */
  layoutEditorOpen: boolean
  /** Open or close the layout editor. */
  setLayoutEditorOpen: (open: boolean) => void
}

/** Zustand slice: the layout boxes and their editor. */
export const createLayoutSlice: StateCreator<
  StudioStore,
  [],
  [],
  LayoutSlice
> = (set) => ({
  layoutBoxes: [],
  layoutEditorOpen: false,

  setLayoutBoxes: (boxes) => {
    set({ layoutBoxes: parseLayoutBoxes(boxes) })
    schedulePersistImageSession()
  },

  setLayoutEditorOpen: (layoutEditorOpen) => set({ layoutEditorOpen }),
})
