"use client"

import { useState } from "react"
import {
  selectCanGenerate,
  selectCanStepStage,
  selectPreviewItem,
  selectShowAdvancedRail,
  selectShowGalleryRail,
  selectShowLiveStage,
  selectShowVariationsGrid,
  selectStageBatchSlots,
  selectStageDims,
  selectStageInsetLeft,
  selectStageInsetRight,
  selectStudioLabel,
} from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { readGenerateLane } from "@/lib/generate-lane"

/** Stage store bindings: insets, live vs still src, lightbox (with stepping), and follow-live. */
export function useMediaStageProps() {
  const showAdvancedRail = useStudioSelector(selectShowAdvancedRail)
  const showGalleryRail = useStudioSelector(selectShowGalleryRail)
  const studioLabel = useStudioSelector(selectStudioLabel)
  const canGenerate = useStudioSelector(selectCanGenerate)
  const setPrompt = useStudioStore((s) => s.setPrompt)
  const stageInsetLeft = useStudioSelector(selectStageInsetLeft)
  const stageInsetRight = useStudioSelector(selectStageInsetRight)
  const stageDims = useStudioSelector(selectStageDims)
  const followLive = useStudioStore((s) => s.followLive)
  const livePreviewSrc = useStudioStore((s) => s.livePreviewSrc)
  const pendingPreviewSrc = useStudioStore((s) => s.pendingPreviewSrc)
  const enterFollowLive = useStudioStore((s) => s.enterFollowLive)
  const previewItem = useStudioSelector(selectPreviewItem)
  const gallerySrc = useStudioStore((s) => s.gallerySrc)
  const promotePendingPreview = useStudioStore((s) => s.promotePendingPreview)
  const sideRailWidth = useStudioStore((s) => s.SIDE_RAIL_WIDTH)
  const laneRunning = useStudioStore(
    (s) => readGenerateLane(s.jobQueue).state === "running"
  )
  const showLiveStage = useStudioSelector(selectShowLiveStage)
  const canStepBack = useStudioStore((s) => selectCanStepStage(s, -1))
  const canStepForward = useStudioStore((s) => selectCanStepStage(s, 1))
  const stepStage = useStudioStore((s) => s.stepStage)
  const deleteGalleryItem = useStudioStore((s) => s.handleDeleteGalleryItem)
  const batchSlots = useStudioSelector(selectStageBatchSlots)
  const showVariationsGrid = useStudioSelector(selectShowVariationsGrid)
  const selectedGalleryId = useStudioStore((s) => s.selectedGalleryId)
  const selectGalleryItem = useStudioStore((s) => s.selectGalleryItem)
  const setStageView = useStudioStore((s) => s.setStageView)

  const [lightboxWanted, setLightboxOpen] = useState(false)
  // Following a generate that has no frame yet: the still on stage is old.
  const waitingForFirstFrame = followLive && laneRunning && !showLiveStage
  const showLiveGhost = Boolean(livePreviewSrc || pendingPreviewSrc)
  const stageSrc = showLiveStage
    ? (livePreviewSrc ?? pendingPreviewSrc)
    : previewItem
      ? gallerySrc(previewItem.path)
      : null
  // What the lightbox shows, not its URL: each live frame has a new `?t=` URL, and
  // resetting on that flickered and lost the zoom on every frame.
  const lightboxKey = showLiveStage ? "live" : (previewItem?.id ?? null)
  // Nothing to show closes it for good, so a failed job's empty stage can't leave it
  // waiting to pop open again on the next run.
  if (lightboxWanted && !stageSrc) setLightboxOpen(false)
  const lightboxOpen = lightboxWanted && stageSrc !== null

  return {
    showAdvancedRail,
    showGalleryRail,
    studioLabel,
    canGenerate,
    /** Put an example prompt from the empty stage in the prompt box. */
    applyExamplePrompt: setPrompt,
    stageInsetLeft,
    stageInsetRight,
    stageDims,
    followLive,
    livePreviewSrc,
    pendingPreviewSrc,
    enterFollowLive,
    previewItem,
    gallerySrc,
    promotePendingPreview,
    sideRailWidth,
    lightboxOpen,
    lightboxKey,
    setLightboxOpen,
    canStepBack,
    canStepForward,
    stepStage,
    deleteGalleryItem,
    showLiveStage,
    waitingForFirstFrame,
    showLiveGhost,
    stageSrc,
    batchSlots,
    showVariationsGrid,
    selectedGalleryId,
    /** Switch between one image and the variations grid of the stage's batch. */
    toggleVariationsGrid: () =>
      setStageView(showVariationsGrid ? "single" : "grid"),
    /** Show one image of the grid on its own. */
    showVariation: (id: string) => {
      selectGalleryItem(id)
      setStageView("single")
    },
    /** Show the image being generated on its own. */
    showLiveVariation: () => {
      enterFollowLive()
      setStageView("single")
    },
  }
}
