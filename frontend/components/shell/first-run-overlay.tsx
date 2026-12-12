"use client"

import { useEffect, useEffectEvent, useRef, useState } from "react"
import { BrandMark } from "@/components/brand/brand-mark"
import { BlueprintStep } from "@/components/shell/first-run/blueprint-step"
import { ChatModelStep } from "@/components/shell/first-run/chat-model-step"
import { GpuStep } from "@/components/shell/first-run/gpu-step"
import { InstallStep } from "@/components/shell/first-run/install-step"
import { SpecsStep } from "@/components/shell/first-run/specs-step"
import { StartModeStep } from "@/components/shell/first-run/start-mode-step"
import { FirstRunStageProvider } from "@/components/shell/first-run/step-frame"
import { StorageStep } from "@/components/shell/first-run/storage-step"
import { useFirstRunInstall } from "@/components/shell/first-run/use-first-run-install"
import {
  useCoverPhase,
  useStageHandoff,
} from "@/components/shell/first-run/use-overlay-transitions"
import { Titlebar } from "@/components/shell/titlebar"
import { SETTING_GPU_VENDOR } from "@/lib/setting-keys"
import { InstallGateDialogs } from "@/components/studio/install-gate-dialogs"
import { useStudioStore } from "@/components/studio/store"
import { useMediaQuery } from "@/hooks/use-media-query"
import { useModalLayer } from "@/hooks/use-modal-layer"
import type { AppMode } from "@/lib/app-mode"
import { chatEnabled } from "@/lib/chat/flag"
import {
  bytesToGb,
  chatModelRequired,
  firstRunBackStep,
  firstRunWizardTransition,
  gpuUnsupportedReason,
  isComfyInstalling,
  mergeSystemSpecs,
  needsAccount,
  needsFirstRun,
  officialBlueprintsForFirstRun,
  parseFirstRunState,
  pickFirstRunBlueprintId,
  resumeFirstRun,
  serializeFirstRunState,
  SETTING_FIRST_RUN_STATE,
  type FirstRunWizardContext,
  type FirstRunWizardEvent,
  type FirstRunState,
} from "@/lib/first-run"
import {
  detectGpu,
  getDataDirInfo,
  getSystemSpecs,
  isTauri,
  listPromptToolsModels,
  listSettings,
  setSetting,
  type DataDirInfo,
  type SystemSpecs,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { cn } from "@/lib/utils"

const INITIAL_WIZARD: FirstRunState = {
  step: "blueprint",
  blueprintId: null,
  specsBypassed: false,
  chatModelId: null,
  startMode: null,
}

function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

/**
 * First-run wizard: a modal cover over the studio until ComfyUI and the first Blueprint
 * (and, when starting in Chat, the chat model) are installed, then it saves
 * `first_run_complete` and never shows again. It loads and saves progress, runs
 * `firstRunWizardTransition` for every step move, and renders one step component at a
 * time (`./first-run/*`).
 */
export function FirstRunOverlay() {
  const startupHydrated = useStudioStore((s) => s.startupHydrated)
  const firstRunComplete = useStudioStore((s) => s.firstRunComplete)
  const blueprintsLoaded = useStudioStore((s) => s.blueprintsLoaded)
  const blueprintsError = useStudioStore((s) => s.blueprintsError)
  const reloadBlueprints = useStudioStore((s) => s.reloadBlueprints)
  const blueprints = useStudioStore((s) => s.blueprints)
  const sizesProbing = useStudioStore((s) => s.sizesProbing)
  const runtimes = useStudioStore((s) => s.runtimes)
  const gpu = useStudioStore((s) => s.gpu)
  const setGpu = useStudioStore((s) => s.setGpu)
  const setGpuVendorDialogOpen = useStudioStore((s) => s.setGpuVendorDialogOpen)
  const setFirstRunCoverReady = useStudioStore((s) => s.setFirstRunCoverReady)
  const passInstallGates = useStudioStore((s) => s.passInstallGates)
  const promptToolsModels = useStudioStore((s) => s.promptToolsModels)
  const setPromptToolsModels = useStudioStore((s) => s.setPromptToolsModels)
  const reducedMotion = useMediaQuery("(prefers-reduced-motion: reduce)")
  const coverRef = useRef<HTMLDivElement>(null)
  // Chat mode on: setup asks how to start; starting in Chat, it also asks for the chat
  // model and installs it with the Blueprint.
  const chatOn = chatEnabled()

  const [wizard, setWizard] = useState<FirstRunState>(INITIAL_WIZARD)
  const [bootstrapped, setBootstrapped] = useState(false)
  const [systemSpecs, setSystemSpecs] = useState<SystemSpecs | null>(null)
  const [storageInfo, setStorageInfo] = useState<DataDirInfo | null>(null)
  const [savedVendor, setSavedVendor] = useState<string | null>(null)
  // The Blueprint step's Continue is waiting on the pick's token / licence dialogs.
  const [checkingAccount, setCheckingAccount] = useState(false)
  // The pick whose token or licence dialog the user cancelled (suggests a no-account pick).
  const [accountDeclinedId, setAccountDeclinedId] = useState<string | null>(
    null
  )
  // Why the chat model list couldn't be loaded (the Chat model step shows it with Retry).
  const [chatModelsError, setChatModelsError] = useState<string | null>(null)

  const gateOpen = isTauri() && needsFirstRun(firstRunComplete)
  const cover = useCoverPhase({
    // The saved first-run flag is the only gate: uninstalling Blueprints later never
    // brings the wizard back.
    wanted: gateOpen,
    // Once showing, stay up until the runtime job ends (extensions included), even
    // though configure already wrote the install path mid-job.
    holdOpen: isTauri() && isComfyInstalling(runtimes),
    canShow: startupHydrated && blueprintsLoaded && bootstrapped,
    // Forget this session's wizard state on close, so a later show starts fresh from
    // saved progress instead of sitting on a stale "already started" install.
    onHidden: () => {
      install.reset()
      setBootstrapped(false)
    },
  })
  const { phase } = cover
  const showing = phase !== "hidden" && cover.readyToShow
  useModalLayer(coverRef, showing)

  const needsChatModel = chatModelRequired(chatOn, wizard.startMode)
  const install = useFirstRunInstall({
    step: wizard.step,
    blueprintId: wizard.blueprintId,
    chatModelRequired: needsChatModel,
    chatModelId: wizard.chatModelId,
    landInChat: chatOn && wizard.startMode === "chat",
    hidden: phase === "hidden",
  })
  const stage = useStageHandoff({ step: wizard.step, reducedMotion })

  // Show the resumed step at once (no fade) and mark the wizard loaded.
  const applyResume = useEffectEvent((resume: FirstRunState) => {
    setWizard(resume)
    stage.jumpTo(resume.step)
    setBootstrapped(true)
  })

  // Load persisted progress once hydrate + catalog are ready and the wizard is needed.
  useEffect(() => {
    if (!gateOpen || !startupHydrated || !blueprintsLoaded || bootstrapped) {
      return
    }
    let cancelled = false
    ;(async () => {
      // Startup already asked for the GPU; reuse it. If that answer hasn't landed yet,
      // the backend shares its single probe with this call rather than probing again.
      const knownGpu = useStudioStore.getState().gpu
      const withChat = chatEnabled()
      const [settings, dataDir, specsRaw, gpuInfo, chatModels] =
        await Promise.all([
          listSettings().catch(() => ({}) as Record<string, string>),
          getDataDirInfo().catch(() => null),
          getSystemSpecs().catch(() => null),
          knownGpu ? null : detectGpu().catch(() => null),
          // The Chat model step's choices: sizes, and the one this GPU suits.
          withChat
            ? listPromptToolsModels().then(
                (models) => ({ models, error: null }),
                (e: unknown) => ({ models: null, error: errorText(e) })
              )
            : null,
        ])
      if (cancelled) return
      if (chatModels?.models) setPromptToolsModels(chatModels.models)
      setChatModelsError(chatModels?.error ?? null)
      if (dataDir) setStorageInfo(dataDir)
      if (gpuInfo) setGpu(gpuInfo)
      const gpu = gpuInfo ?? useStudioStore.getState().gpu
      const specs = mergeSystemSpecs(specsRaw, gpu)
      setSystemSpecs(specs)
      const vendor = settings[SETTING_GPU_VENDOR]?.trim() || ""
      setSavedVendor(vendor || null)
      const resume = resumeFirstRun({
        persisted: parseFirstRunState(settings[SETTING_FIRST_RUN_STATE]),
        gpu,
        savedVendor: vendor,
        storageChosen: dataDir?.storageChosen ?? true,
        specs,
        catalog: officialBlueprintsForFirstRun(
          useStudioStore.getState().blueprints
        ),
        chatEnabled: withChat,
      })
      applyResume(resume)
      // First-run GPU pick lives in this overlay — never open the dialog.
      setGpuVendorDialogOpen(false)
    })().catch((e: unknown) =>
      notifyHostError(e, "Couldn't load your setup progress")
    )
    return () => {
      cancelled = true
    }
  }, [
    gateOpen,
    startupHydrated,
    blueprintsLoaded,
    bootstrapped,
    setGpu,
    setGpuVendorDialogOpen,
    setPromptToolsModels,
  ])

  // Signal StartupOverlay only once we're fully covering (opaque shell + content).
  useEffect(() => {
    setFirstRunCoverReady(phase === "run")
    return () => setFirstRunCoverReady(false)
  }, [phase, setFirstRunCoverReady])

  const wizardContext: FirstRunWizardContext = {
    gpu,
    specs: systemSpecs,
    storageChosen: storageInfo?.storageChosen ?? true,
    chatEnabled: chatOn,
  }
  const catalog = officialBlueprintsForFirstRun(blueprints)
  const vramGb = bytesToGb(systemSpecs?.vramBytes)

  /**
   * Move the wizard through `events` in order and save the new step (a pick alone isn't
   * saved).
   */
  async function send(...events: FirstRunWizardEvent[]) {
    const next = events.reduce(
      (state, event) => firstRunWizardTransition(state, event, wizardContext),
      wizard
    )
    if (next === wizard) return
    setWizard(next)
    if (next.step === wizard.step) return
    await setSetting(
      SETTING_FIRST_RUN_STATE,
      serializeFirstRunState(next)
    ).catch(() => {})
  }

  /** {@link send} from a handler. It never rejects: a failed save of the step is ignored. */
  function sendNow(...events: FirstRunWizardEvent[]) {
    send(...events).catch(() => {})
  }

  /**
   * Blueprint step's Continue. A pick that needs an account first runs the token and
   * licence dialogs here in setup; a cancel stays on the picks. A pick that needs no
   * account goes straight on to Install.
   */
  async function continueFromBlueprint() {
    const pick = catalog.find((bp) => bp.id === wizard.blueprintId)
    if (pick && needsAccount(pick)) {
      setCheckingAccount(true)
      let passed = false
      try {
        passed = await passInstallGates({ kind: "blueprint", id: pick.id })
      } finally {
        setCheckingAccount(false)
      }
      setAccountDeclinedId(passed ? null : pick.id)
      if (!passed) return
    }
    await send({ type: "continue" })
  }

  /**
   * Start-mode step's Continue: record the mode shown as picked (setup lands in it when it
   * is done, and the next launch opens in it) and move on. It is not Settings → Start in,
   * which stays "Where I left off".
   */
  async function continueFromStartMode(mode: AppMode) {
    await send(
      { type: "select-start-mode", startMode: mode },
      { type: "continue" }
    )
  }

  /** Load the chat model list again, after it failed (the Chat model step's Retry). */
  async function retryChatModels() {
    try {
      setPromptToolsModels(await listPromptToolsModels())
      setChatModelsError(null)
    } catch (e) {
      setChatModelsError(errorText(e))
    }
  }

  const goBack = () => sendNow({ type: "back" })
  const hasBack =
    firstRunBackStep(
      { step: stage.stageStep, startMode: wizard.startMode },
      wizardContext
    ) != null

  async function retryCatalog() {
    if (!(await reloadBlueprints())) return
    const fresh = officialBlueprintsForFirstRun(
      useStudioStore.getState().blueprints
    )
    // Update from the latest state: Back may have been pressed while the reload ran,
    // and a pick never changes the step, so there is nothing to save.
    setWizard((prev) =>
      firstRunWizardTransition(
        prev,
        {
          type: "select-blueprint",
          blueprintId: pickFirstRunBlueprintId(fresh, prev.blueprintId, vramGb),
        },
        wizardContext
      )
    )
  }

  if (!showing) return null

  function renderStep() {
    switch (stage.stageStep) {
      case "specs":
        return (
          <SpecsStep
            systemSpecs={systemSpecs}
            gpuProblem={gpuUnsupportedReason(gpu)}
            onContinue={() => sendNow({ type: "continue" })}
          />
        )
      case "mode":
        return (
          <StartModeStep
            selected={wizard.startMode}
            onSelect={(mode) =>
              sendNow({ type: "select-start-mode", startMode: mode })
            }
            onContinue={(mode) => {
              // It goes through send, which never rejects.
              continueFromStartMode(mode).catch(() => {})
            }}
            onBack={hasBack ? goBack : undefined}
          />
        )
      case "storage":
        return (
          <StorageStep
            storageInfo={storageInfo}
            onStorageInfo={setStorageInfo}
            onDone={() => send({ type: "continue" })}
            onBack={hasBack ? goBack : undefined}
          />
        )
      case "gpu":
        return (
          <GpuStep
            gpu={gpu}
            savedVendor={savedVendor}
            onSaved={async (vendor) => {
              // ComfyUI starts on the Blueprint step with the GPU saved then; coming
              // back and picking another vendor needs that install redone.
              if (savedVendor && vendor !== savedVendor) {
                await install.restartRuntime()
              }
              setSavedVendor(vendor)
              await send({ type: "continue" })
            }}
            onBack={goBack}
          />
        )
      case "blueprint":
        return (
          <BlueprintStep
            catalog={catalog}
            catalogError={blueprintsError}
            vramGb={vramGb}
            sizesProbing={sizesProbing}
            selectedId={wizard.blueprintId}
            checkingAccount={checkingAccount}
            accountDeclined={
              accountDeclinedId != null &&
              accountDeclinedId === wizard.blueprintId
            }
            onSelect={(id) =>
              sendNow({ type: "select-blueprint", blueprintId: id })
            }
            onRetryCatalog={retryCatalog}
            onContinue={() => {
              // The account checks show their own failure, and send never rejects.
              continueFromBlueprint().catch(() => {})
            }}
            onBack={goBack}
          />
        )
      case "chat-model":
        return (
          <ChatModelStep
            models={promptToolsModels}
            loadError={chatModelsError}
            selectedId={wizard.chatModelId}
            onSelect={(id) =>
              sendNow({ type: "select-chat-model", chatModelId: id })
            }
            onRetry={retryChatModels}
            // The step shows the recommended model as picked until the user picks one,
            // so Continue records what it shows before moving on.
            onContinue={(id) =>
              sendNow(
                { type: "select-chat-model", chatModelId: id },
                { type: "continue" }
              )
            }
            onBack={goBack}
          />
        )
      case "install":
        return (
          <InstallStep
            title={install.status.title}
            blueprintId={wizard.blueprintId}
            chatModelId={needsChatModel ? wizard.chatModelId : null}
            backLabel={
              needsChatModel ? "Change chat model" : "Change Blueprint"
            }
            comfyReady={install.status.runtimeReady}
            error={install.error}
            onRetry={install.retry}
            setupJobStatus={install.status.setupJob?.status ?? null}
            controlBusy={install.controlBusy}
            // Pause, Resume and Change Blueprint each show their own failure.
            onPause={() => install.pause().catch(() => {})}
            onResume={() => install.resume().catch(() => {})}
            onChangeBlueprint={() =>
              install.changeBlueprint(goBack).catch(() => {})
            }
          />
        )
    }
  }

  return (
    <div
      ref={coverRef}
      tabIndex={-1}
      className={cn(
        // Below toasts, so setup errors and "Can't close yet" stay visible.
        // StartupOverlay stays higher so it can hand off without flashing studio.
        "fixed inset-0 z-(--z-first-run) flex flex-col bg-background outline-none",
        phase === "exit" && "opacity-0 transition-opacity duration-300 ease-out"
      )}
      role="dialog"
      aria-modal="true"
      aria-label="Set up Open Gen Studio"
    >
      <Titlebar
        leading={
          <div className="flex items-center gap-2 text-sm font-medium">
            <BrandMark className="size-4" />
            <span className="hidden sm:inline">Open Gen Studio</span>
          </div>
        }
      />
      <div className="relative flex min-h-0 flex-1 flex-col">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_60%_45%_at_50%_48%,var(--card)_0%,transparent_70%)]"
        />

        <div
          className={cn(
            // Stable column: centered stage above a fixed footer.
            "relative mx-auto flex min-h-0 w-full max-w-4xl flex-1 flex-col px-4",
            phase === "enter" && "opacity-0",
            phase === "run" &&
              "opacity-100 transition-opacity duration-300 ease-out"
          )}
        >
          <FirstRunStageProvider
            value={{ anim: stage.anim, reducedMotion }}
            key={stage.stageStep}
          >
            {renderStep()}
          </FirstRunStageProvider>
        </div>
      </div>
      {/* Token and licence dialogs open inside the cover, above setup; the studio's copy
          stays unmounted while the cover is up (`firstRunCoverReady`). */}
      {phase === "run" ? <InstallGateDialogs container={coverRef} /> : null}
    </div>
  )
}
