"use client"

import { useShallow } from "zustand/react/shallow"
import {
  selectActiveArch,
  selectAdvancedRailOpen,
  selectActiveLoraStack,
  selectSkippedLoraStack,
  selectAdvancedControls,
  selectGallerySeed,
  selectLoraInstallingKey,
  selectLoraQueuedKeys,
  selectSelected,
  selectSupportsLoras,
  selectUpscaleInstallingId,
  selectUpscalePendingIds,
  selectUpscaleQueuedIds,
} from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"

/** Advanced-rail store bindings: controls, LoRA stack, ControlNet, Refine, and install chips. */
export function useAdvancedRailProps() {
  const studioTab = useStudioStore((s) => s.studioTab)
  const selected = useStudioSelector(selectSelected)

  const advanced = useStudioStore(
    useShallow((s) => ({
      // What shows: a narrow window can collapse an open rail.
      open: selectAdvancedRailOpen(s),
      setOpen: s.setAdvancedOpen,
      controlValues: s.controlValues,
      setControlValues: s.setControlValues,
      loraPacks: s.loraPacks,
      setLoraStack: s.setLoraStack,
      setLoraPickerOpen: s.setLoraPickerOpen,
      beginLoraInstall: s.beginLoraInstall,
      isInstalled: s.isInstalled,
      upscaleEnabled: s.upscaleEnabled,
      setUpscaleEnabled: s.setUpscaleEnabled,
      upscaleModelId: s.upscaleModelId,
      setUpscaleModelId: s.setUpscaleModelId,
      usduEnabled: s.usduEnabled,
      setUsduEnabled: s.setUsduEnabled,
      usduScale: s.usduScale,
      setUsduScale: s.setUsduScale,
      usduSteps: s.usduSteps,
      setUsduSteps: s.setUsduSteps,
      usduDenoise: s.usduDenoise,
      setUsduDenoise: s.setUsduDenoise,
      upscaleModels: s.upscaleModels,
      usduReady: s.usduReady,
      beginUpscaleInstall: s.beginUpscaleInstall,
      beginUsduInstall: s.beginUsduInstall,
    }))
  )
  const controlNet = useStudioStore(
    useShallow((s) => ({
      controlImage: s.controlImage,
      controlType: s.controlType,
      setControlType: s.setControlType,
      controlModel: s.controlModel,
      setControlModel: s.setControlModel,
      controlStrength: s.controlStrength,
      setControlStrength: s.setControlStrength,
      controlNetModels: s.controlNetModels,
      setControlImage: s.setControlImage,
      handleControlImageFile: s.handleControlImageFile,
      loadControlNetModels: s.loadControlNetModels,
      openControlNetModelsFolder: s.openControlNetModelsFolder,
    }))
  )
  const advancedControls = useStudioSelector(selectAdvancedControls)
  const gallerySeed = useStudioSelector(selectGallerySeed)
  const supportsLoras = useStudioSelector(selectSupportsLoras)
  const activeArch = useStudioSelector(selectActiveArch)
  const activeLoraStack = useStudioSelector(selectActiveLoraStack)
  const skippedLoraStack = useStudioSelector(selectSkippedLoraStack)
  const loraInstallingKey = useStudioSelector(selectLoraInstallingKey)
  const loraQueuedKeys = useStudioSelector(selectLoraQueuedKeys)
  const upscaleInstallingId = useStudioSelector(selectUpscaleInstallingId)
  const upscaleQueuedIds = useStudioSelector(selectUpscaleQueuedIds)
  const upscalePendingIds = useStudioSelector(selectUpscalePendingIds)

  return {
    studioTab,
    selected,
    advanced,
    controlNet,
    advancedControls,
    gallerySeed,
    supportsLoras,
    activeArch,
    activeLoraStack,
    skippedLoraStack,
    loraInstallingKey,
    loraQueuedKeys,
    upscaleInstallingId,
    upscaleQueuedIds,
    upscalePendingIds,
  }
}
