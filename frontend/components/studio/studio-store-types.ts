import type { CatalogSlice } from "./slices/catalog"
import type { ChatSlice } from "./slices/chat"
import type { ControlNetSlice } from "./slices/controlnet"
import type { GenerationSlice } from "./slices/generation"
import type { GallerySlice } from "./slices/gallery"
import type { LayoutSlice } from "./slices/layout"
import type { DownloadsSlice } from "./slices/downloads"
import type { RuntimeSlice } from "./slices/runtime"
import type { RefineSlice } from "./slices/refine"
import type { SegmentSlice } from "./slices/segment"
import type { SettingsSlice } from "./slices/settings"
import type { StyleReferenceSlice } from "./slices/style-reference"
import type { ToolsSlice } from "./slices/tools"
import type { UiSlice } from "./slices/ui"

/** Full Zustand studio store: catalog, generate, ControlNet, style reference, layout boxes, gallery, downloads, Select by name and Remove background, settings, tools, chat, UI. */
export type StudioStore = CatalogSlice &
  GenerationSlice &
  ControlNetSlice &
  StyleReferenceSlice &
  LayoutSlice &
  GallerySlice &
  DownloadsSlice &
  RuntimeSlice &
  RefineSlice &
  SegmentSlice &
  SettingsSlice &
  ToolsSlice &
  ChatSlice &
  UiSlice
