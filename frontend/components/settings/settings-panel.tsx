"use client"

import { useEffect, useState, useSyncExternalStore } from "react"
import {
  GpuVendorDialog,
  vendorOptionsFromAdapters,
} from "@/components/dialogs"
import {
  StudioPanel,
  StudioPanelBody,
  StudioPanelHeader,
} from "@/components/shell"
import { SettingsAboutCard } from "@/components/settings/settings-about-card"
import { SettingsComfyCard } from "@/components/settings/settings-comfy-card"
import {
  nvidiaOverrideLabel,
  SettingsGpuCard,
} from "@/components/settings/settings-gpu-card"
import { SettingsLaunchCard } from "@/components/settings/settings-launch-card"
import { SettingsModelsCard } from "@/components/settings/settings-models-card"
import { SettingsGalleryCard } from "@/components/settings/settings-gallery-card"
import { SettingsStartModeCard } from "@/components/settings/settings-start-mode-card"
import { SettingsStorageCard } from "@/components/settings/settings-storage-card"
import { SettingsSwitchCard } from "@/components/settings/settings-switch-card"
import { SettingsTokenCard } from "@/components/settings/settings-token-card"
import {
  comfyLaunchOptions,
  isTauri,
  listSettings,
  runtimePinsStatus,
  setComfyLaunchOptions,
  setSetting,
  type ComfyLaunchState,
  type DownloadSpec,
  type GpuInfo,
  type GpuVendor,
  type LaunchOptions,
  type NvidiaVariant,
  type PortableKind,
  type RuntimeInstall,
  type RuntimePinsStatus,
} from "@/lib/host"
import { parseStartIn, SETTING_START_IN, type StartIn } from "@/lib/app-mode"
import { chatEnabled } from "@/lib/chat/flag"
import { notifyHostError } from "@/lib/host-error"
import { notifySuccess } from "@/lib/notify"
import {
  SETTING_GPU_VENDOR,
  SETTING_NVIDIA_PORTABLE_OVERRIDE,
} from "@/components/studio/slices/helpers"
import {
  SETTING_EXPORT_PARAMETERS,
  SETTING_NOTIFY_WHEN_DONE,
  SETTING_SMALLER_MODEL_FILES,
} from "@/lib/setting-keys"

type SettingsPanelProps = {
  onBrowseModels: () => void
  comfy: RuntimeInstall | null | undefined
  comfyHealthy: boolean
  runtimeMessage: string | null
  runtimeBusy: boolean
  /** Generate / Prompt Tools jobs running or waiting for the GPU; Settings warns before Reinstall / Stop. */
  activeJobCount?: number
  onInstallComfy: () => void
  onStartComfy: () => void
  onStopComfy: () => void
  /** Stop and start ComfyUI so changed launch options apply now. */
  onRestartComfy: () => void
  hasHfToken: boolean
  hfToken: string
  onHfTokenChange: (value: string) => void
  hfTokenDirty: boolean
  hfTokenSaving: boolean
  onSaveHfToken: () => void
  onClearHfToken: () => void
  hasCivitaiToken: boolean
  civitaiToken: string
  onCivitaiTokenChange: (value: string) => void
  civitaiTokenDirty: boolean
  civitaiTokenSaving: boolean
  onSaveCivitaiToken: () => void
  onClearCivitaiToken: () => void
  /** Env var also supplying the HF token (`HF_TOKEN`…); Clear can't stop it. */
  hfTokenEnvVar?: string | null
  hfTokenReadError?: string | null
  /** `CIVITAI_API_KEY` when set; Clear can't stop it. */
  civitaiTokenEnvVar?: string | null
  civitaiTokenReadError?: string | null
  gpu: GpuInfo | null
  /** Storage just deleted Image to Prompt uploads; the panel drops one it was showing. */
  onToolUploadsCleaned?: () => void
  /** Storage just uninstalled an upscaler or Prompt Tools; cached readiness is checked again. */
  onExtraUninstalled?: (spec: DownloadSpec) => void
  /** List the gallery folder's images that are not in the gallery again; says how it went. */
  onRescanGallery: () => Promise<void>
}

const subscribeNoop = () => () => {}

/** The ComfyUI build an NVIDIA choice installs. */
const NVIDIA_BUILD: Record<NvidiaVariant, PortableKind> = {
  modern: "nvidiaModern",
  cu126: "nvidiaCu126",
}

/** Settings page: hydrates GPU pins/vendor, persists the NVIDIA build choice, and reinstalls Comfy when the vendor changes. */
export function SettingsPanel({
  onBrowseModels,
  comfy,
  comfyHealthy,
  runtimeMessage,
  runtimeBusy,
  activeJobCount,
  onInstallComfy,
  onStartComfy,
  onStopComfy,
  onRestartComfy,
  hasHfToken,
  hfToken,
  onHfTokenChange,
  hfTokenDirty,
  hfTokenSaving,
  onSaveHfToken,
  onClearHfToken,
  hasCivitaiToken,
  civitaiToken,
  onCivitaiTokenChange,
  civitaiTokenDirty,
  civitaiTokenSaving,
  onSaveCivitaiToken,
  onClearCivitaiToken,
  hfTokenEnvVar,
  hfTokenReadError,
  civitaiTokenEnvVar,
  civitaiTokenReadError,
  gpu,
  onToolUploadsCleaned,
  onExtraUninstalled,
  onRescanGallery,
}: SettingsPanelProps) {
  const [pins, setPins] = useState<RuntimePinsStatus | null>(null)
  const [savedVendor, setSavedVendor] = useState<GpuVendor | null>(null)
  // "Change GPU…" waits for the saved vendor, so the dialog never starts from a stale one.
  const [settingsLoaded, setSettingsLoaded] = useState(false)
  const [nvidiaOverride, setNvidiaOverride] = useState<"" | NvidiaVariant>("")
  const [changeGpuOpen, setChangeGpuOpen] = useState(false)
  const [overrideBusy, setOverrideBusy] = useState(false)
  // Bumped when a GPU setting changes, so the expected build is re-read.
  const [pinsReload, setPinsReload] = useState(0)
  const [launch, setLaunch] = useState<ComfyLaunchState | null>(null)
  const [launchSaving, setLaunchSaving] = useState(false)
  // On until the user turns it off (no row reads as on).
  const [notifyWhenDone, setNotifyWhenDone] = useState(true)
  const [notifySaving, setNotifySaving] = useState(false)
  // On until the user turns it off (no row reads as on).
  const [exportParameters, setExportParameters] = useState(true)
  const [exportParametersSaving, setExportParametersSaving] = useState(false)
  // On until the user turns it off (no row reads as on).
  const [smallerModelFiles, setSmallerModelFiles] = useState(true)
  const [smallerModelFilesSaving, setSmallerModelFilesSaving] = useState(false)
  // Where I left off until a saved row says Studio or Chat (setup never saves one).
  const [startIn, setStartIn] = useState<StartIn>("last")
  const [startInSaving, setStartInSaving] = useState(false)
  // Off while prerendering (no localStorage there), so the static page hydrates cleanly.
  const chatOn = useSyncExternalStore(subscribeNoop, chatEnabled, () => false)

  // Re-read when ComfyUI starts or stops: "still running the old options" depends on it.
  // Also after a GPU vendor change, which forgets the chosen card in Rust: a stale copy
  // here would save it back with the next toggle.
  useEffect(() => {
    if (!isTauri()) return
    let cancelled = false
    void comfyLaunchOptions()
      .then((state) => {
        if (!cancelled) setLaunch(state)
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [comfy?.status, runtimeBusy, pinsReload])

  useEffect(() => {
    if (!isTauri()) return
    let cancelled = false
    void runtimePinsStatus()
      .then((status) => {
        if (!cancelled) setPins(status)
      })
      .catch(() => {
        if (!cancelled) setPins(null)
      })
    void listSettings()
      .then((settings) => {
        if (cancelled) return
        const v = settings[SETTING_GPU_VENDOR]?.trim()
        setSavedVendor(
          v === "nvidia" || v === "amd" || v === "intel" ? v : null
        )
        const ov = settings[SETTING_NVIDIA_PORTABLE_OVERRIDE]?.trim()
        setNvidiaOverride(ov === "modern" || ov === "cu126" ? ov : "")
        setNotifyWhenDone(settings[SETTING_NOTIFY_WHEN_DONE] !== "0")
        setExportParameters(settings[SETTING_EXPORT_PARAMETERS] !== "0")
        setSmallerModelFiles(settings[SETTING_SMALLER_MODEL_FILES] !== "0")
        setStartIn(parseStartIn(settings[SETTING_START_IN]))
        setSettingsLoaded(true)
      })
      .catch(() => {
        if (!cancelled) setSettingsLoaded(true)
      })
    return () => {
      cancelled = true
    }
  }, [comfy?.version, comfy?.status, runtimeBusy, pinsReload])

  const vendorOptions = gpu ? vendorOptionsFromAdapters(gpu.adapters) : []
  const canChangeVendor =
    vendorOptions.length >= 2 && (settingsLoaded || !isTauri())
  const activeVendor = savedVendor ?? gpu?.vendor ?? null
  const activeAdapter =
    (activeVendor && gpu?.adapters.find((a) => a.vendor === activeVendor)) ||
    gpu?.adapters[0] ||
    null

  async function saveNvidiaOverride(next: "" | NvidiaVariant) {
    setOverrideBusy(true)
    try {
      await setSetting(SETTING_NVIDIA_PORTABLE_OVERRIDE, next)
      setNvidiaOverride(next)
      setPinsReload((n) => n + 1)
      // Saved is not in use: the installed ComfyUI keeps its build until a reinstall.
      const installed = pins?.comfyBuildInstalled ?? null
      notifySuccess(
        `NVIDIA build: ${nvidiaOverrideLabel(next)}`,
        next && installed && installed !== NVIDIA_BUILD[next]
          ? "Reinstall ComfyUI to start using it."
          : undefined
      )
    } catch (e) {
      notifyHostError(e, "Couldn't save the NVIDIA build")
    } finally {
      setOverrideBusy(false)
    }
  }

  async function saveLaunch(next: LaunchOptions) {
    setLaunchSaving(true)
    try {
      setLaunch(await setComfyLaunchOptions(next))
    } catch (e) {
      notifyHostError(e, "Couldn't save the ComfyUI launch options")
    } finally {
      setLaunchSaving(false)
    }
  }

  async function saveNotifyWhenDone(next: boolean) {
    setNotifySaving(true)
    try {
      await setSetting(SETTING_NOTIFY_WHEN_DONE, next ? "1" : "0")
      setNotifyWhenDone(next)
    } catch (e) {
      notifyHostError(e, "Couldn't save the notification setting")
    } finally {
      setNotifySaving(false)
    }
  }

  async function saveExportParameters(next: boolean) {
    setExportParametersSaving(true)
    try {
      await setSetting(SETTING_EXPORT_PARAMETERS, next ? "1" : "0")
      setExportParameters(next)
    } catch (e) {
      notifyHostError(e, "Couldn't save the export setting")
    } finally {
      setExportParametersSaving(false)
    }
  }

  // Rust sends `blueprints://updated` after this one, so the Blueprint list shows the files
  // (and download sizes) the new choice picks.
  async function saveSmallerModelFiles(next: boolean) {
    setSmallerModelFilesSaving(true)
    try {
      await setSetting(SETTING_SMALLER_MODEL_FILES, next ? "1" : "0")
      setSmallerModelFiles(next)
    } catch (e) {
      notifyHostError(e, "Couldn't save the model files setting")
    } finally {
      setSmallerModelFilesSaving(false)
    }
  }

  async function saveStartIn(next: StartIn) {
    setStartInSaving(true)
    try {
      await setSetting(SETTING_START_IN, next)
      setStartIn(next)
    } catch (e) {
      notifyHostError(e, "Couldn't save the start mode")
    } finally {
      setStartInSaving(false)
    }
  }

  return (
    <>
      <StudioPanel>
        <StudioPanelHeader
          title="Settings"
          description="Your GPU, ComfyUI, storage and account keys on this PC."
        />
        <StudioPanelBody className="gap-4 text-sm">
          {chatOn ? (
            <SettingsStartModeCard
              startIn={startIn}
              saving={startInSaving || (isTauri() && !settingsLoaded)}
              // Each save shows its own failure.
              onChange={(next) => saveStartIn(next).catch(() => {})}
            />
          ) : null}
          <SettingsGpuCard
            gpu={gpu}
            activeVendor={activeVendor}
            activeAdapter={activeAdapter}
            installedBuild={pins?.comfyBuildInstalled ?? null}
            expectedBuild={pins?.comfyBuildExpected ?? null}
            nvidiaOverride={nvidiaOverride}
            canChangeVendor={canChangeVendor}
            overrideBusy={overrideBusy}
            onChangeGpu={() => setChangeGpuOpen(true)}
            // Each save shows its own failure.
            onSaveNvidiaOverride={(next) =>
              saveNvidiaOverride(next).catch(() => {})
            }
          />
          <SettingsModelsCard onBrowseModels={onBrowseModels} />
          <SettingsSwitchCard
            title="Smaller model files for my GPU"
            description="On NVIDIA RTX 20-series cards and newer, some Blueprints download smaller versions of their model files (int8, and nvfp4 on RTX 50-series), which take less disk space and memory. Turn this off to always get the standard files. AMD and Intel cards always get the standard files, and files you already installed keep being used."
            enabled={smallerModelFiles}
            saving={smallerModelFilesSaving || (isTauri() && !settingsLoaded)}
            // Each save shows its own failure.
            onChange={(next) => saveSmallerModelFiles(next).catch(() => {})}
          />
          <SettingsStorageCard
            onUploadsCleaned={onToolUploadsCleaned}
            onExtraUninstalled={onExtraUninstalled}
          />
          <SettingsGalleryCard onRescan={onRescanGallery} />
          <SettingsComfyCard
            comfy={comfy}
            comfyHealthy={comfyHealthy}
            runtimeMessage={runtimeMessage}
            runtimeBusy={runtimeBusy}
            activeJobCount={activeJobCount}
            pins={pins}
            onInstallComfy={onInstallComfy}
            onStartComfy={onStartComfy}
            onStopComfy={onStopComfy}
          />
          {launch ? (
            <SettingsLaunchCard
              launch={launch}
              adapters={gpu?.adapters ?? []}
              saving={launchSaving}
              runtimeBusy={runtimeBusy}
              activeJobCount={activeJobCount ?? 0}
              // Each save shows its own failure.
              onChange={(next) => saveLaunch(next).catch(() => {})}
              onRestart={onRestartComfy}
            />
          ) : null}
          <SettingsSwitchCard
            title="Notify me when work finishes"
            description="Shows a system notification when images or installs finish while Open Gen Studio is in the background."
            enabled={notifyWhenDone}
            saving={notifySaving || (isTauri() && !settingsLoaded)}
            // Each save shows its own failure.
            onChange={(next) => saveNotifyWhenDone(next).catch(() => {})}
          />
          <SettingsSwitchCard
            title="Add prompt and settings to saved images"
            description="When you export, save as or drag out an image, its prompt, negative prompt, seed, steps and other settings go into the file, in the same form as Automatic1111. Sites like Civitai read them from there. Your gallery copy is never changed."
            enabled={exportParameters}
            saving={exportParametersSaving || (isTauri() && !settingsLoaded)}
            // Each save shows its own failure.
            onChange={(next) => saveExportParameters(next).catch(() => {})}
          />
          <SettingsTokenCard
            title="Hugging Face"
            description="Access token for gated models (e.g. Black Forest Labs). Accept the model license on Hugging Face first, then paste a token with read access. Tokens are stored in the OS credential store, not in app files."
            savedLabel="Token saved on this device"
            hasToken={hasHfToken}
            token={hfToken}
            onTokenChange={onHfTokenChange}
            dirty={hfTokenDirty}
            saving={hfTokenSaving}
            onSave={onSaveHfToken}
            onClear={onClearHfToken}
            fieldLabel="Access token"
            placeholderUnset="hf_…"
            placeholderReplace="Enter new token to replace…"
            saveLabel="Save token"
            savingLabel="Saving…"
            externalLabel="Get a token"
            externalUrl="https://huggingface.co/settings/tokens/new?preset=read-only"
            envVar={hfTokenEnvVar}
            readError={hfTokenReadError}
          />
          <SettingsTokenCard
            title="CivitAI"
            description={
              <>
                API key for model downloads. On your account page, scroll to{" "}
                <span className="font-medium text-foreground">API Keys</span>,
                create a key, then paste it here. Keys are stored in the OS
                credential store, not in app files.
              </>
            }
            savedLabel="API key saved on this device"
            hasToken={hasCivitaiToken}
            token={civitaiToken}
            onTokenChange={onCivitaiTokenChange}
            dirty={civitaiTokenDirty}
            saving={civitaiTokenSaving}
            onSave={onSaveCivitaiToken}
            onClear={onClearCivitaiToken}
            fieldLabel="API key"
            placeholderUnset="Paste API key…"
            placeholderReplace="Enter new key to replace…"
            saveLabel="Save key"
            savingLabel="Saving…"
            externalLabel="Open account settings"
            externalUrl="https://civitai.com/user/account"
            envVar={civitaiTokenEnvVar}
            readError={civitaiTokenReadError}
          />
          <SettingsAboutCard />
        </StudioPanelBody>
      </StudioPanel>

      <GpuVendorDialog
        open={changeGpuOpen}
        onOpenChange={setChangeGpuOpen}
        options={vendorOptions}
        initialVendor={savedVendor ?? gpu?.vendor}
        onConfirm={async (vendor) => {
          // Same GPU: nothing to save, and no multi-GB reinstall.
          if (vendor === savedVendor) {
            setChangeGpuOpen(false)
            return
          }
          await setSetting(SETTING_GPU_VENDOR, vendor)
          setSavedVendor(vendor)
          setPinsReload((n) => n + 1)
          setChangeGpuOpen(false)
          notifySuccess("GPU updated", "Downloading ComfyUI for this GPU…")
          onInstallComfy()
        }}
      />
    </>
  )
}
