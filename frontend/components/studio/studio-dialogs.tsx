"use client"

import { isRecipeArch } from "@/lib/arch"
import { useShallow } from "zustand/react/shallow"
import {
  BlueprintPickerDialog,
  LoraPickerDialog,
  ModelsLibraryDialog,
} from "@/components/libraries"
import {
  CivitaiTokenDialog,
  GatedModelDialog,
  GpuVendorDialog,
  HfTokenDialog,
  vendorOptionsFromAdapters,
} from "@/components/dialogs"
import { JobQueueExpandDialog } from "@/components/jobs/job-queue-expand-dialog"
import { StudioUpscaleDialog } from "@/components/studio/studio-upscale-dialog"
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
import {
  bytesToGb,
  needsOnboarding,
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
  const upscaleBusyIds = useStudioSelector(selectUpscaleBusyIds)

  const tokens = useStudioStore(
    useShallow((s) => ({
      gatedOpen: s.gatedModelDialogOpen,
      gatedRepos: s.gatedModelRepos,
      handleGatedConfirm: s.handleGatedModelDialogConfirm,
      hfOpen: s.hfTokenDialogOpen,
      civitaiOpen: s.civitaiTokenDialogOpen,
      pendingInstall: s.pendingInstall,
      dismissGate: s.dismissInstallGate,
      blueprints: s.blueprints,
      handleHfConfirm: s.handleHfTokenDialogConfirm,
      handleCivitaiConfirm: s.handleCivitaiTokenDialogConfirm,
    }))
  )
  const pending = tokens.pendingInstall
  // Remount each dialog per waiting install, so a new gate never shows an old draft.
  const pendingKey = pending ? `${pending.kind}:${pending.id}` : null
  const pendingName = !pending
    ? null
    : pending.kind === "blueprint"
      ? (tokens.blueprints.find((b) => b.id === pending.id)?.name ?? null)
      : (lora.packs.find((p) => p.id === pending.id)?.name ?? null)
  // Closing a gate dialog (Cancel, Esc, ×) drops the waiting install; confirms close the
  // dialogs from the store instead, so they never come through here.
  const onGateOpenChange = (open: boolean) => {
    if (!open) tokens.dismissGate()
  }

  const gpu = useStudioStore((s) => s.gpu)
  const firstRunComplete = useStudioStore((s) => s.firstRunComplete)
  const gpuVendorDialogOpen = useStudioStore((s) => s.gpuVendorDialogOpen)
  const setGpuVendorDialogOpen = useStudioStore((s) => s.setGpuVendorDialogOpen)
  const handleInstallComfy = useStudioStore((s) => s.handleInstallComfy)
  const gpuVendorOptions = gpu ? vendorOptionsFromAdapters(gpu.adapters) : []
  const onboardingOwnsGpu = needsOnboarding(firstRunComplete)
  // Warn before removing the last Official Blueprint (the wizard won't come back).
  const soleOfficialId = soleInstalledOfficialBlueprintId(tokens.blueprints)

  return (
    <>
      <JobQueueExpandDialog />

      <StudioUpscaleDialog />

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
        onInstall={(id) => void picker.onInstall(id)}
        onUninstall={(id) => void picker.onUninstall(id)}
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
          void lora.beginLoraInstall(id, arch)
        }}
        onUninstall={(id, arch) => {
          if (!isRecipeArch(arch)) return
          void lora.beginLoraUninstall(id, arch)
        }}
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
          void lora.beginLoraInstall(id, arch)
        }}
        onInstallUpscaler={(id) => {
          void beginUpscaleInstall(id)
        }}
      />

      <GatedModelDialog
        key={
          tokens.gatedOpen
            ? (pendingKey ?? "gated-model")
            : "gated-model-closed"
        }
        open={tokens.gatedOpen}
        onOpenChange={onGateOpenChange}
        blueprintName={pendingName}
        repos={tokens.gatedRepos}
        onConfirm={tokens.handleGatedConfirm}
      />

      <HfTokenDialog
        key={tokens.hfOpen ? (pendingKey ?? "hf-token") : "hf-token-closed"}
        open={tokens.hfOpen}
        onOpenChange={onGateOpenChange}
        blueprintName={pendingName}
        onConfirm={tokens.handleHfConfirm}
      />

      <CivitaiTokenDialog
        key={
          tokens.civitaiOpen
            ? (pendingKey ?? "civitai-token")
            : "civitai-token-closed"
        }
        open={tokens.civitaiOpen}
        onOpenChange={onGateOpenChange}
        blueprintName={pendingName}
        onConfirm={tokens.handleCivitaiConfirm}
      />

      <GpuVendorDialog
        open={gpuVendorDialogOpen && !onboardingOwnsGpu}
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
