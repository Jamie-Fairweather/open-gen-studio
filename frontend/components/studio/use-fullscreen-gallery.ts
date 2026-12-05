"use client"

import { useEffect, useState } from "react"
import { FULLSCREEN_TILE_DEFAULT } from "@/components/workspace/fullscreen-gallery"

/** A dialog other than the full-screen gallery itself (the viewer, Settings…). */
const OTHER_DIALOG =
  '[role="dialog"]:not([data-slot="fullscreen-gallery"]), [role="alertdialog"]'

/** Ctrl+Shift+G (Cmd+Shift+G on a Mac): open or close the full-screen gallery. */
export function isFullscreenGalleryShortcut(
  event: Pick<
    KeyboardEvent,
    "key" | "ctrlKey" | "metaKey" | "shiftKey" | "altKey"
  >
): boolean {
  return (
    (event.ctrlKey || event.metaKey) &&
    event.shiftKey &&
    !event.altKey &&
    event.key.toLowerCase() === "g"
  )
}

/**
 * Open state and tile size of the full-screen gallery, and its Ctrl+Shift+G shortcut.
 * It shows only while `available` (the studio shows a gallery); leaving such a page
 * closes it for good. The tile size outlives closing, for the rest of the session.
 */
export function useFullscreenGallery(available: boolean) {
  const [wanted, setOpen] = useState(false)
  const [tileSize, setTileSize] = useState(FULLSCREEN_TILE_DEFAULT)
  if (wanted && !available) setOpen(false)

  useEffect(() => {
    if (!available) return
    const onKeyDown = (event: KeyboardEvent) => {
      // Not `defaultPrevented`: release builds block the browser's Ctrl+G (find)
      // before this runs, and that must not swallow the shortcut.
      if (event.repeat || !isFullscreenGalleryShortcut(event)) return
      const target = event.target instanceof Element ? event.target : null
      // Another dialog is on top: the shortcut would open the gallery behind it.
      if (target?.closest(OTHER_DIALOG)) return
      event.preventDefault()
      setOpen((open) => !open)
    }
    window.addEventListener("keydown", onKeyDown)
    return () => window.removeEventListener("keydown", onKeyDown)
  }, [available])

  return {
    open: wanted && available,
    setOpen,
    tileSize,
    setTileSize,
  }
}
