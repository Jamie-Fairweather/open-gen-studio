"use client"

import { create } from "zustand"
import { useShallow } from "zustand/react/shallow"
import { createCatalogSlice } from "./slices/catalog"
import { createChatSlice } from "./slices/chat"
import { createControlNetSlice } from "./slices/controlnet"
import { createGenerationSlice } from "./slices/generation"
import { createGallerySlice } from "./slices/gallery"
import { createLayoutSlice } from "./slices/layout"
import { createDownloadsSlice } from "./slices/downloads"
import { createRuntimeSlice } from "./slices/runtime"
import { createRefineSlice } from "./slices/refine"
import { createSegmentSlice } from "./slices/segment"
import { createSettingsSlice } from "./slices/settings"
import { createStyleReferenceSlice } from "./slices/style-reference"
import { createToolsSlice } from "./slices/tools"
import { createUiSlice } from "./slices/ui"
import { bindSessionPersist } from "./slices/session-persist"
import type { StudioStore } from "./studio-store-types"

export type { StudioStore } from "./studio-store-types"

export const useStudioStore = create<StudioStore>()((...a) => ({
  ...createCatalogSlice(...a),
  ...createGenerationSlice(...a),
  ...createControlNetSlice(...a),
  ...createStyleReferenceSlice(...a),
  ...createLayoutSlice(...a),
  ...createGallerySlice(...a),
  ...createDownloadsSlice(...a),
  ...createRuntimeSlice(...a),
  ...createRefineSlice(...a),
  ...createSegmentSlice(...a),
  ...createSettingsSlice(...a),
  ...createToolsSlice(...a),
  ...createChatSlice(...a),
  ...createUiSlice(...a),
}))

bindSessionPersist(() => useStudioStore.getState())

/**
 * Subscribe with shallow equality. Required for selectors that return
 * new arrays/objects each call - otherwise useSyncExternalStore loops.
 */
export function useStudioSelector<T>(selector: (state: StudioStore) => T): T {
  return useStudioStore(useShallow(selector))
}
