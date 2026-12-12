"use client"

import { isRecipeArch } from "@/lib/arch"
import { useShallow } from "zustand/react/shallow"
import {
  BlueprintPickerDialog,
  LoraPickerDialog,
  ModelsLibraryDialog,
} from "@/components/catalog"
import {
  GpuVendorDialog,
  vendorOptionsFromAdapters,
} from "@/components/dialogs"
import { JobQueueExpandDialog } from "@/components/jobs/job-queue-expand-dialog"
import { InstallGateDialogs } from "@/components/studio/install-gate-dialogs"
import { StudioUpscaleDialog } from "@/components/studio/studio-upscale-dialog"
import { StudioMaskEditorDialog } from "@/components/studio/studio-mask-editor-dialog"
import { StudioLayoutEditorDialog } from "@/components/studio/studio-layout-editor-dialog"
import { SETTING_GPU_VENDOR } from "@/components/studio/slices/helpers"
import { setSetting } from "@/lib/host"
import {
  selectActiveArch,
  selectActiveDetail,
  selectActiveLoraStack,
  selectActiveSelectedId,
  selectInstallingId,
  selectInstallQueue,
  selectLoraInstallingKey,
  selectLoraQueuedKeys,
  selectTabBlueprints,
  selectUpscaleBusyIds,
} from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { pushStudioPath } from "@/components/studio/studio-router"
import {
  bytesToGb,
  needsFirstRun,
  soleInstalledOfficialBlueprintId,
  vramBytesFromGpu,
} from "@/lib/first-run"
import { notifySuccess } from "@/lib/notify"

/** Store-wired dialogs mounted once under studio chrome. */
export function StudioDialogs() {
  const picker = useStudioStore(
    useShallow((s) => ({
      open: s.pickerOpen,
      onOpenChange: s.setPickerOpen,
      onSelect: s.selectBlueprint,
      onInstall: s.handleInstallBlueprint,
      onUninstall: s.handleUninstallBlueprint,
      sizesProbing: s.sizesProbing,
    }))
  )
  const tabBlueprints = useStudioSelector(selectTabBlueprints)
  const activeSelectedId = useStudioSelector(selectActiveSelectedId)
  const installingId = useStudioSelector(selectInstallingId)
  const installQueue = useStudioSelector(selectInstallQueue)

  const lora = useStudioStore(
    useShallow((s) => ({
      open: s.loraPickerOpen,
      onOpenChange: s.setLoraPickerOpen,
      packs: s.loraPacks,
      setLoraStack: s.setLoraStack,
      beginLoraInstall: s.beginLoraInstall,
      beginLoraUninstall: s.beginLoraUninstall,
    }))
  )
  const activeArch = useStudioSelector(selectActiveArch)
  const activeLoraStack = useStudioSelector(selectActiveLoraStack)
  const loraInstallingKey = useStudioSelector(selectLoraInstallingKey)
  const loraQueuedKeys = useStudioSelector(selectLoraQueuedKeys)

  const modelsOpen = useStudioStore((s) => s.modelsOpen)
  const setModelsOpen = useStudioStore((s) => s.setModelsOpen)
  const activeDetail = useStudioSelector(selectActiveDetail)
  const beginUpscaleInstall = useStudioStore((s) => s.beginUpscaleInstall)
  const beginUpscaleUninstall = useStudioStore((s) => s.beginUpscaleUninstall)
  const upscaleBusyIds = useStudioSelector(selectUpscaleBusyIds)

  const blueprints = useStudioStore((s) => s.blueprints)
  // While the setup cover is up it shows the install gates itself, above the cover.
  const firstRunCoverReady = useStudioStore((s) => s.firstRunCoverReady)

  const gpu = useStudioStore((s) => s.gpu)
  const firstRunComplete = useStudioStore((s) => s.firstRunComplete)
  const gpuVendorDialogOpen = useStudioStore((s) => s.gpuVendorDialogOpen)
  const setGpuVendorDialogOpen = useStudioStore((s) => s.setGpuVendorDialogOpen)
  const handleInstallComfy = useStudioStore((s) => s.handleInstallComfy)
  const gpuVendorOptions = gpu ? vendorOptionsFromAdapters(gpu.adapters) : []
  const firstRunOwnsGpu = needsFirstRun(firstRunComplete)
  // Warn before removing the last Official Blueprint (the wizard won't come back).
  const soleOfficialId = soleInstalledOfficialBlueprintId(blueprints)

  return (
    <>
      <JobQueueExpandDialog />

      <StudioUpscaleDialog />

      <StudioMaskEditorDialog />
      <StudioLayoutEditorDialog />

      <BlueprintPickerDialog
        open={picker.open}
        onOpenChange={picker.onOpenChange}
        blueprints={tabBlueprints}
        selectedId={activeSelectedId}
        installingId={installingId}
        queuedIds={installQueue}
        sizesProbing={picker.sizesProbing}
        vramGb={bytesToGb(vramBytesFromGpu(gpu))}
        soleOfficialId={soleOfficialId}
        onSelect={picker.onSelect}
        // The install and the uninstall each show their own failure.
        onInstall={(id) => picker.onInstall(id).catch(() => {})}
        onUninstall={(id) => picker.onUninstall(id).catch(() => {})}
      />

      <LoraPickerDialog
        open={lora.open}
        onOpenChange={lora.onOpenChange}
        packs={lora.packs}
        arch={activeArch}
        selectedIds={activeLoraStack.map((entry) => entry.id)}
        installingKey={loraInstallingKey}
        queuedKeys={loraQueuedKeys}
        onSelect={(id) => {
          const pack = lora.packs.find((p) => p.id === id)
          if (!pack) return
          lora.setLoraStack((prev) => {
            if (prev.some((entry) => entry.id === id)) return prev
            return [...prev, { id, strength: pack.defaultStrength ?? 1 }]
          })
        }}
        onInstall={(id, arch) => {
          if (!isRecipeArch(arch)) return
          lora.beginLoraInstall(id, arch).catch(() => {})
        }}
        onUninstall={(id, arch) => {
          if (!isRecipeArch(arch)) return
          lora.beginLoraUninstall(id, arch).catch(() => {})
        }}
        onOpenCreator={() => pushStudioPath("/creator?mode=lora")}
      />

      <ModelsLibraryDialog
        open={modelsOpen}
        onOpenChange={setModelsOpen}
        preferArch={activeDetail?.arch ?? null}
        loraBusyKeys={
          loraInstallingKey
            ? [loraInstallingKey, ...loraQueuedKeys]
            : loraQueuedKeys
        }
        upscaleBusyIds={upscaleBusyIds}
        onInstallLora={(id, arch) => {
          if (!isRecipeArch(arch)) return
          lora.beginLoraInstall(id, arch).catch(() => {})
        }}
        onInstallUpscaler={(id) => {
          beginUpscaleInstall(id).catch(() => {})
        }}
        onUninstallUpscaler={(id) => {
          // Shows its own outcome and failure.
          beginUpscaleUninstall(id).catch(() => {})
        }}
      />

      {firstRunCoverReady ? null : <InstallGateDialogs />}

      <GpuVendorDialog
        open={gpuVendorDialogOpen && !firstRunOwnsGpu}
        onOpenChange={setGpuVendorDialogOpen}
        options={gpuVendorOptions}
        onConfirm={async (vendor) => {
          // A failed save rejects into the dialog, which shows it and stays open.
          await setSetting(SETTING_GPU_VENDOR, vendor)
          setGpuVendorDialogOpen(false)
          notifySuccess("GPU selected", "Installing the matching runtime…")
          // Kick install now that a vendor is chosen (auto-install was skipped). It
          // explains its own failures with a toast; the rethrow only tells callers.
          handleInstallComfy().catch(() => {})
        }}
      />
    </>
  )
}
