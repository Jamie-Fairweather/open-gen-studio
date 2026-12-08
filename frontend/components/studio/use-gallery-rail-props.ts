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
import type { GalleryViewProps } from "@/components/workspace/gallery-panel"
import { controlNetFamily } from "@/lib/controlnet"
import { galleryTabFor } from "@/lib/gallery-pages"
import { listGalleryBlueprints } from "@/lib/host"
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

/** What `useGalleryRailProps` returns. */
export type GalleryRailProps = ReturnType<typeof useGalleryRailProps>

/**
 * The gallery view props every page with a gallery passes (the Image page's rail and
 * full-screen gallery, and Chat's full-screen gallery):
 * the list, its filter and paging, and the actions that work anywhere. A page adds the
 * Image-only hand-offs (Vary, Edit, Upscale…) and its stage's live tile and viewer itself.
 */
export function sharedGalleryView(
  { gallery, tabGallery, imageActions }: GalleryRailProps,
  title: string
): GalleryViewProps {
  return {
    title,
    items: tabGallery,
    selectedId: gallery.selectedId,
    onSelect: gallery.selectItem,
    onDelete: gallery.onDelete,
    onCopy: gallery.onCopy,
    onReveal: gallery.onReveal,
    onReusePrompt: gallery.onReusePrompt,
    onReuseSettings: gallery.onReuseSettings,
    onImageToPrompt: gallery.onImageToPrompt,
    // Edit with no Blueprint that can: the Blueprint picker installs one.
    onInstallEditBlueprint: () => gallery.setPickerOpen(true),
    imageActions,
    hasMore: gallery.hasMore,
    total: gallery.total,
    onLoadMore: gallery.onLoadMore,
    filter: gallery.filter,
    onFilterChange: gallery.onFilterChange,
    loadBlueprints: listGalleryBlueprints,
    category: gallery.category,
    onFavorite: gallery.onFavorite,
    onDeleteMany: gallery.onDeleteMany,
    onExport: gallery.onExport,
    onSaveAs: gallery.onSaveAs,
    onDragOut: gallery.onDragOut,
  }
}
