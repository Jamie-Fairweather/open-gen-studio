"use client"

import { useShallow } from "zustand/react/shallow"
import { SettingsPanel } from "@/components/settings"
import { selectComfy } from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import type { DownloadSpec } from "@/lib/host"
import { isToolUpload } from "@/lib/prompt-tools"

/** Storage deleted Image to Prompt uploads: stop showing the ones that are gone. */
function dropDeletedToolUpload() {
  const { imageToPrompt, patchImageToPrompt } = useStudioStore.getState()
  // A queued job still reads its uploads, so the host kept those.
  if (imageToPrompt.busy) return
  const kept = imageToPrompt.imagePaths.filter((p) => !isToolUpload(p))
  if (kept.length !== imageToPrompt.imagePaths.length) {
    patchImageToPrompt({ imagePaths: kept })
  }
}

/**
 * Storage uninstalled an extra. The tools' cached Prompt Tools answer is checked again, and
 * the ControlNet lists load again; upscalers reload on their own `upscale://updated`.
 */
function refreshUninstalledExtra(spec: DownloadSpec) {
  if (spec.kind === "control-model") {
    // Each load shows its own failure.
    useStudioStore
      .getState()
      .refreshControlModels(spec.id)
      .catch(() => {})
    return
  }
  if (spec.kind !== "prompt-tools") return
  // A failed check keeps the last answer; the tool checks again when it opens.
  useStudioStore
    .getState()
    .refreshPromptToolsModels()
    .catch(() => {})
}

export default function SettingsStudioPage() {
  const setModelsOpen = useStudioStore((s) => s.setModelsOpen)
  const comfy = useStudioSelector(selectComfy)
  const settings = useStudioStore(
    useShallow((s) => ({
      comfyHealthy: s.comfyHealthy,
      runtimeMessage: s.runtimeMessage,
      runtimeBusy: s.runtimeBusy,
      activeJobCount: s.jobQueue.length,
      onInstallComfy: s.handleInstallComfy,
      onStartComfy: s.handleStartComfy,
      onStopComfy: s.handleStopComfy,
      onRestartComfy: s.handleRestartComfy,
      hasHfToken: s.hasHfToken,
      hfToken: s.hfToken,
      setHfToken: s.setHfToken,
      setHfTokenDirty: s.setHfTokenDirty,
      hfTokenDirty: s.hfTokenDirty,
      hfTokenSaving: s.hfTokenSaving,
      onSaveHfToken: s.handleSaveHfToken,
      onClearHfToken: s.handleClearHfToken,
      hasCivitaiToken: s.hasCivitaiToken,
      civitaiToken: s.civitaiToken,
      setCivitaiToken: s.setCivitaiToken,
      setCivitaiTokenDirty: s.setCivitaiTokenDirty,
      civitaiTokenDirty: s.civitaiTokenDirty,
      civitaiTokenSaving: s.civitaiTokenSaving,
      onSaveCivitaiToken: s.handleSaveCivitaiToken,
      onClearCivitaiToken: s.handleClearCivitaiToken,
      hfTokenEnvVar: s.hfTokenEnvVar,
      hfTokenReadError: s.hfTokenReadError,
      civitaiTokenEnvVar: s.civitaiTokenEnvVar,
      civitaiTokenReadError: s.civitaiTokenReadError,
      gpu: s.gpu,
      onRescanGallery: s.handleRescanGalleryFolder,
    }))
  )

  return (
    <div className="absolute inset-0 flex flex-col">
      <SettingsPanel
        onBrowseModels={() => setModelsOpen(true)}
        comfy={comfy}
        comfyHealthy={settings.comfyHealthy}
        runtimeMessage={settings.runtimeMessage}
        runtimeBusy={settings.runtimeBusy}
        activeJobCount={settings.activeJobCount}
        // The install explains its own failures with a toast (and opens the GPU picker
        // when one is needed); its rethrow is for callers that wait on it.
        onInstallComfy={() => void settings.onInstallComfy().catch(() => {})}
        // Start, stop and restart each show their own failure.
        onStartComfy={() => settings.onStartComfy().catch(() => {})}
        onStopComfy={() => settings.onStopComfy().catch(() => {})}
        onRestartComfy={() => settings.onRestartComfy().catch(() => {})}
        hasHfToken={settings.hasHfToken}
        hfToken={settings.hfToken}
        onHfTokenChange={(value) => {
          settings.setHfToken(value)
          settings.setHfTokenDirty(true)
        }}
        hfTokenDirty={settings.hfTokenDirty}
        hfTokenSaving={settings.hfTokenSaving}
        // Saving and clearing a key each show their own failure.
        onSaveHfToken={() => settings.onSaveHfToken().catch(() => {})}
        onClearHfToken={() => settings.onClearHfToken().catch(() => {})}
        hasCivitaiToken={settings.hasCivitaiToken}
        civitaiToken={settings.civitaiToken}
        onCivitaiTokenChange={(value) => {
          settings.setCivitaiToken(value)
          settings.setCivitaiTokenDirty(true)
        }}
        civitaiTokenDirty={settings.civitaiTokenDirty}
        civitaiTokenSaving={settings.civitaiTokenSaving}
        onSaveCivitaiToken={() => settings.onSaveCivitaiToken().catch(() => {})}
        onClearCivitaiToken={() =>
          settings.onClearCivitaiToken().catch(() => {})
        }
        hfTokenEnvVar={settings.hfTokenEnvVar}
        hfTokenReadError={settings.hfTokenReadError}
        civitaiTokenEnvVar={settings.civitaiTokenEnvVar}
        civitaiTokenReadError={settings.civitaiTokenReadError}
        gpu={settings.gpu}
        onToolUploadsCleaned={dropDeletedToolUpload}
        onExtraUninstalled={refreshUninstalledExtra}
        onRescanGallery={settings.onRescanGallery}
      />
    </div>
  )
}
