"use client"

import { useShallow } from "zustand/react/shallow"
import {
  selectGalleryRailOpen,
  selectTabGallery,
  selectTabGalleryCount,
  selectTabGalleryPaging,
} from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { galleryTabFor } from "@/lib/gallery-pages"

/**
 * Gallery-rail store bindings plus the tab-filtered item list. Every callback is a
 * store action, so it keeps its identity and memoised tiles skip re-rendering.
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
      onUseAsControl: s.handleUseAsControlImage,
      onInpaint: s.handleInpaintGalleryImage,
      onShowSource: s.handleShowGallerySource,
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

  return { gallery, tabGallery }
}
