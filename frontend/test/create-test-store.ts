import { create } from "zustand"
import { createCatalogSlice } from "@/components/studio/slices/catalog"
import { createChatSlice } from "@/components/studio/slices/chat"
import { createControlNetSlice } from "@/components/studio/slices/controlnet"
import { createDownloadsSlice } from "@/components/studio/slices/downloads"
import { createGallerySlice } from "@/components/studio/slices/gallery"
import { createGenerationSlice } from "@/components/studio/slices/generation"
import { createLayoutSlice } from "@/components/studio/slices/layout"
import { createRefineSlice } from "@/components/studio/slices/refine"
import { createRuntimeSlice } from "@/components/studio/slices/runtime"
import { createSegmentSlice } from "@/components/studio/slices/segment"
import { createSettingsSlice } from "@/components/studio/slices/settings"
import { createStyleReferenceSlice } from "@/components/studio/slices/style-reference"
import { createToolsSlice } from "@/components/studio/slices/tools"
import { createUiSlice } from "@/components/studio/slices/ui"
import type { StudioStore } from "@/components/studio/studio-store-types"

/** Isolated store (no session-persist bind) for slice/listener unit tests. */
export function createTestStudioStore() {
  return create<StudioStore>()((...a) => ({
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
}
