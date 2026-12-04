"use client"

import { useEffect } from "react"
import { RAILS_SIDE_BY_SIDE_MIN_WIDTH } from "@/components/shell/side-rail"
import { useStudioStore } from "@/components/studio/store"
import { useMediaQuery } from "@/hooks/use-media-query"

/**
 * Tell the store when the window is too narrow for both side rails, so only one shows
 * (`selectAdvancedRailOpen` / `selectGalleryRailOpen`). Mount once, on the media page.
 */
export function useRailsFitWindow() {
  const narrow = useMediaQuery({ max: RAILS_SIDE_BY_SIDE_MIN_WIDTH })
  const setNarrowWindow = useStudioStore((s) => s.setNarrowWindow)
  useEffect(() => {
    setNarrowWindow(narrow)
  }, [narrow, setNarrowWindow])
}
