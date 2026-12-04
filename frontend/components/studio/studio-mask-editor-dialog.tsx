"use client"

import { useEffect } from "react"
import { useShallow } from "zustand/react/shallow"
import { MaskEditorDialog } from "@/components/workspace"
import { selectControlModelBusyIds } from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { gallerySrc, segmentationModel } from "@/lib/host"

/**
 * The inpaint mask editor over the store's start image (opened from the prompt
 * bar's Vary control, the image viewer's Inpaint button, or Generate on an
 * inpaint Blueprint). Apply keeps the mask and outpaint on the start image.
 * Select by name masks what the user names, with the WeVisOne-VL catalog model
 * (its Download button shows until it is installed).
 */
export function StudioMaskEditorDialog() {
  const s = useStudioStore(
    useShallow((s) => ({
      open: s.inpaintEditorOpen,
      setOpen: s.setInpaintEditorOpen,
      startImage: s.startImage,
      apply: s.applyInpaint,
      catalog: s.controlModelsCatalog,
      loadCatalog: s.loadControlModels,
      installModel: s.beginControlModelInstall,
      selectMask: s.selectMask,
      selectMaskNote: s.selectMaskNote,
      selectedMask: s.selectedMask,
      selectByName: s.handleSelectByName,
      resetSelectByName: s.resetSelectByName,
      takeSelectedMask: s.takeSelectedMask,
    }))
  )
  const busyIds = useStudioSelector(selectControlModelBusyIds)
  const image = s.startImage
  const model = segmentationModel(s.catalog)
  // A mask made for another picture never lands on this one.
  const selected =
    s.selectedMask && image && s.selectedMask.imagePath === image.path
      ? s.selectedMask
      : null
  const staleMask = s.selectedMask !== null && selected === null

  // The editor says whether Select by name's model is installed: list the catalog
  // the first time it opens.
  const { open, catalog, loadCatalog, takeSelectedMask } = s
  useEffect(() => {
    // The listing shows its own failure.
    if (open && catalog === null) loadCatalog().catch(() => {})
  }, [open, catalog, loadCatalog])
  useEffect(() => {
    if (staleMask) takeSelectedMask()
  }, [staleMask, takeSelectedMask])

  return (
    <MaskEditorDialog
      open={s.open}
      onOpenChange={s.setOpen}
      src={image ? gallerySrc(image.path, image.sourceId) : null}
      maskSrc={image?.maskPath ? gallerySrc(image.maskPath) : null}
      outpaint={image?.outpaint ?? null}
      // The store says itself when the mask can't be saved.
      onApply={(edit) => {
        s.apply(edit).catch(() => {})
      }}
      selectByName={{
        model,
        modelBusy: model !== null && busyIds.includes(model.id),
        onInstallModel: () => {
          // The install shows its own failure.
          if (model) s.installModel(model.id).catch(() => {})
        },
        running: s.selectMask?.status ?? null,
        note: s.selectMaskNote,
        mask: selected ? gallerySrc(selected.path) : null,
        onSelect: (query) => {
          // The store shows its own failure.
          s.selectByName(query).catch(() => {})
        },
        onCancel: s.resetSelectByName,
        onMaskTaken: s.takeSelectedMask,
      }}
    />
  )
}
