"use client"

import { useShallow } from "zustand/react/shallow"
import {
  selectActiveArch,
  selectCanEdit,
  selectGalleryRailOpen,
  selectTabGallery,
  selectTabGalleryCount,
  selectTabGalleryPaging,
} from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { controlNetFamily } from "@/lib/controlnet"
import { galleryTabFor } from "@/lib/gallery-pages"
import { inpaintSupported } from "@/lib/inpaint"
import { editBlueprints } from "@/lib/vary"

/**
 * Gallery-rail store bindings plus the tab-filtered item list. Every callback is a
 * store action, so it keeps its identity and memoised tiles skip re-rendering.
 * `imageActions` says what the active Blueprint can do with an image, for the
 * tile menu and the viewer alike.
 */
export function useGalleryRailProps() {
  const gallery = useStudioStore(
    useShallow((s) => ({
      // What shows: a narrow window can collapse an open rail.
      open: selectGalleryRailOpen(s),
      setOpen: s.setGalleryOpen,
      selectedId: s.selectedGalleryId,
      selectItem: s.selectGalleryItem,
      onDelete: s.handleDeleteGalleryItem,
      onCopy: s.handleCopyGalleryImage,
      onReveal: s.handleRevealGalleryItem,
      onReusePrompt: s.handleReuseGalleryPrompt,
      onReuseSettings: s.handleReuseGallerySettings,
      onImageToPrompt: s.handleGalleryImageToPrompt,
      openImageToPrompt: s.openImageToPrompt,
      onUpscale: s.openUpscaleDialog,
      onRemoveBackground: s.handleRemoveBackground,
      onVary: s.handleVaryGalleryImage,
      onEdit: s.handleEditGalleryImage,
      onUseAsControl: s.handleUseAsControlImage,
      onInpaint: s.handleInpaintGalleryImage,
      onShowSource: s.handleShowGallerySource,
      setPickerOpen: s.setPickerOpen,
      hasMore: Boolean(selectTabGalleryPaging(s)?.next),
      // Every image on the tab under the filter, loaded or not.
      total: selectTabGalleryCount(s),
      onLoadMore: s.loadMoreGallery,
      filter: s.galleryFilter,
      onFilterChange: s.setGalleryFilter,
      onFavorite: s.handleFavoriteGalleryItems,
      onDeleteMany: s.handleDeleteGalleryItems,
      onExport: s.handleExportGalleryItems,
      onSaveAs: s.handleSaveGalleryItemAs,
      onDragOut: s.handleDragOutGalleryItems,
      category: galleryTabFor(s.studioTab) ?? undefined,
    }))
  )
  const tabGallery = useStudioSelector(selectTabGallery)
  const blueprints = useStudioSelector((s) => s.blueprints)
  const activeArch = useStudioSelector(selectActiveArch)
  const canEdit = useStudioSelector(selectCanEdit)
  const imageActions = {
    canEdit,
    // Offered only while the active Blueprint can't edit.
    editBlueprints: canEdit ? [] : editBlueprints(blueprints),
    canInpaint: inpaintSupported(activeArch),
    canUseAsControl: controlNetFamily(activeArch) !== null,
  }

  return { gallery, tabGallery, imageActions }
}
