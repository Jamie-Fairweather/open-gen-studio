"use client"

import { useShallow } from "zustand/react/shallow"
import { MaskEditorDialog } from "@/components/workspace"
import { useStudioStore } from "@/components/studio/store"
import { gallerySrc } from "@/lib/host"

/**
 * The inpaint mask editor over the store's start image (opened from the prompt
 * bar's Vary control, the image viewer's Inpaint button, or Generate on an
 * inpaint Blueprint). Apply keeps the mask and outpaint on the start image.
 */
export function StudioMaskEditorDialog() {
  const s = useStudioStore(
    useShallow((s) => ({
      open: s.inpaintEditorOpen,
      setOpen: s.setInpaintEditorOpen,
      startImage: s.startImage,
      apply: s.applyInpaint,
    }))
  )
  const image = s.startImage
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
    />
  )
}
