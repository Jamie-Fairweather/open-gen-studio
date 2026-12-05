"use client"

import { useShallow } from "zustand/react/shallow"
import { LayoutEditorDialog } from "@/components/workspace"
import {
  selectCanLayout,
  selectOutputSize,
} from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { gallerySrc } from "@/lib/host"
import { outpaintGrows } from "@/lib/inpaint"

/**
 * The layout editor over the store's boxes (opened from the prompt bar's
 * Layout button on a Blueprint that reads a layout). Its canvas takes the
 * finished image's shape, over the start image when a Vary or an edit has one
 * (an outpaint grows past the picture, so it draws on a blank canvas then).
 */
export function StudioLayoutEditorDialog() {
  const s = useStudioStore(
    useShallow((s) => ({
      open: s.layoutEditorOpen,
      setOpen: s.setLayoutEditorOpen,
      boxes: s.layoutBoxes,
      setBoxes: s.setLayoutBoxes,
      startImage: s.startImage,
    }))
  )
  const canLayout = useStudioSelector(selectCanLayout)
  const size = useStudioSelector(selectOutputSize)
  const picture =
    s.startImage && !outpaintGrows(s.startImage.outpaint) ? s.startImage : null

  return (
    <LayoutEditorDialog
      open={s.open && canLayout}
      onOpenChange={s.setOpen}
      boxes={s.boxes}
      width={size.width}
      height={size.height}
      backgroundSrc={
        picture ? gallerySrc(picture.path, picture.sourceId) : null
      }
      onApply={s.setBoxes}
    />
  )
}
