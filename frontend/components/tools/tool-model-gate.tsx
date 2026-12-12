"use client"

import {
  DownloadIcon,
  RotateCwIcon,
  Trash2Icon,
  TriangleAlertIcon,
} from "lucide-react"
import { useEffect, useId, useRef, useState, type ReactNode } from "react"
import { isPromptToolsJob } from "@/lib/catalog-install"
import { useStudioStore } from "@/components/studio/store"
import { DownloadActiveJob } from "@/components/catalog/download-active-job"
import { LicenseNote } from "@/components/catalog/license-info"
import {
  ToolChipRow,
  ToolFieldLabel,
  ToolSurface,
} from "@/components/tools/tool-shell"
import { SectionLabel } from "@/components/shell/section-label"
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  RadioGroupPrimitive,
  RadioPrimitive,
} from "@/components/ui/radio-group"
import { Spinner } from "@/components/ui/spinner"
import {
  cancelDownload,
  isTauri,
  listPromptToolsModels,
  pauseDownload,
  resumeDownload,
  setPromptToolsModel,
  type DownloadJobView,
  type PromptToolsModelId,
  type PromptToolsModelInfo,
  type PromptToolsModels,
} from "@/lib/host"
import { explainError } from "@/lib/explain-error"
import { formatBytes } from "@/lib/format"
import { notifyHostError } from "@/lib/host-error"
import { recommendedBadge, smallGpuWarning } from "@/lib/prompt-tools-models"
import { cn } from "@/lib/utils"

/** Prompt-tool model readiness: checking, missing, installing, queued, ready, or failed. */
export type ToolModelPhase =
  "checking" | "missing" | "installing" | "queued" | "ready" | "failed"

/** A host or download error as the panel says it: plain words and a next step, like its toast. */
function plainError(e: unknown, title: string): string {
  const { message, action } = explainError(e, title)
  return `${message} ${action}`
}

/**
 * The newest finished Prompt Tools download when it failed, or null when it didn't (done,
 * cancelled, or none yet). History is newest first.
 */
function lastFailedPromptToolsJob(
  history: DownloadJobView[]
): DownloadJobView | null {
  const last = history.find(isPromptToolsJob)
  return last?.status === "error" ? last : null
}

function findPromptToolsJob(
  active: DownloadJobView | null,
  queued: DownloadJobView[]
): { job: DownloadJobView; place: "active" | "queued" } | null {
  if (active && isPromptToolsJob(active)) {
    return { job: active, place: "active" }
  }
  const q = queued.find(isPromptToolsJob)
  if (q) return { job: q, place: "queued" }
  return null
}

/** The row for model `id` in `models`, or null when it isn't listed. */
function modelInfo(
  models: PromptToolsModels | null,
  id: string | null | undefined
): PromptToolsModelInfo | null {
  return models?.models.find((m) => m.id === id) ?? null
}

/**
 * Track which Prompt Tools model is installed and the install job. Tool UI stays locked
 * until a model is (the host's `active` one); Install gets the model recommended for this
 * GPU. The answer is kept in the store, so a later visit shows the tool at once while a
 * quiet re-check runs; only the very first check shows "Checking model…".
 */
export function useToolModelGate() {
  const downloadSnapshot = useStudioStore((s) => s.downloadSnapshot)
  const downloadSpeedBps = useStudioStore((s) => s.downloadSpeedBps)
  const beginPromptToolsInstall = useStudioStore(
    (s) => s.beginPromptToolsInstall
  )
  const models = useStudioStore((s) => s.promptToolsModels)
  const setModels = useStudioStore((s) => s.setPromptToolsModels)
  const [installError, setInstallError] = useState<string | null>(null)
  // The failed download the user already answered with Install, so its error goes away
  // while the new job is being queued.
  const [retriedJobId, setRetriedJobId] = useState<string | null>(null)
  const [checkFailed, setCheckFailed] = useState(false)

  const active = modelInfo(models, models?.active)
  const recommended = modelInfo(models, models?.recommended)
  // Only before the first answer; a failed first check shows its error instead.
  const checking = models === null && !checkFailed

  const refresh = async () => {
    if (!isTauri()) {
      setModels({
        models: [],
        recommended: "qwen3.5-4b",
        active: null,
        vramBytes: null,
      })
      return
    }
    try {
      setModels(await listPromptToolsModels())
      // A check that works again clears the failed check's error.
      if (checkFailed) {
        setCheckFailed(false)
        setInstallError(null)
      }
    } catch (e) {
      setCheckFailed(true)
      setInstallError(plainError(e, "Couldn't check the model"))
    }
  }

  useEffect(() => {
    // Defer so setState in refresh() is not synchronous in the effect body. refresh()
    // shows its own failure (installError), so it never rejects.
    queueMicrotask(() => {
      refresh().catch(() => {})
    })
    // eslint-disable-next-line react-hooks/exhaustive-deps -- one check per mount
  }, [])

  const matched = findPromptToolsJob(
    downloadSnapshot.active,
    downloadSnapshot.queued
  )

  // The mount effect above already checks; this one only follows later queue changes.
  const queueSeen = useRef(false)
  useEffect(() => {
    if (!queueSeen.current) {
      queueSeen.current = true
      return
    }
    if (!matched && !checking) {
      // refresh shows its own failure.
      queueMicrotask(() => {
        refresh().catch(() => {})
      })
    }
    // Re-check readiness when the shared prompt-tools job leaves the queue.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [matched?.job.id, matched?.job.status, downloadSnapshot.history.length])

  // A download that failed after it was queued: say why instead of quietly going back
  // to "Install".
  const failedJob = matched
    ? null
    : lastFailedPromptToolsJob(downloadSnapshot.history)
  const jobError =
    failedJob && failedJob.id !== retriedJobId
      ? plainError(
          failedJob.error?.trim() || "The download failed.",
          "Install failed"
        )
      : null
  const error = installError ?? jobError

  const ready = Boolean(active?.ready)
  const phase: ToolModelPhase = ready
    ? "ready"
    : matched?.place === "active"
      ? "installing"
      : matched?.place === "queued"
        ? "queued"
        : checking
          ? "checking"
          : error
            ? "failed"
            : "missing"

  const install = async (model: PromptToolsModelId) => {
    setInstallError(null)
    setRetriedJobId(failedJob?.id ?? null)
    try {
      await beginPromptToolsInstall(model)
    } catch (e) {
      // The store already showed a toast; keep the reason next to the button too.
      setInstallError(plainError(e, "Install failed"))
    }
  }

  /**
   * Run the tools on installed model `model` from now on. The switch shows at once (the
   * next run names it); a refusal is said in plain words and the host's answer comes back.
   */
  const chooseModel = async (model: PromptToolsModelId) => {
    if (!models || models.active === model) return
    setModels({ ...models, active: model })
    try {
      await setPromptToolsModel(model)
    } catch (e) {
      notifyHostError(e, "Couldn't switch the model")
      await refresh()
    }
  }

  return {
    phase,
    ready,
    /** Both models with their size, GPU memory need and readiness; empty until checked. */
    models: models?.models ?? [],
    /** The GPU memory the recommendation went by, in bytes; null when unknown. */
    vramBytes: models?.vramBytes ?? null,
    /** The model the tools run; null until one is installed. */
    active,
    /** The model that suits this GPU, picked on the install screen to start with. */
    recommended,
    job: matched?.job ?? null,
    place: matched?.place ?? null,
    speedBps: downloadSpeedBps,
    /** Why the last check, queue or download failed; null when nothing failed. */
    installError: error,
    install,
    chooseModel,
    refresh,
  }
}

/** What `useToolModelGate` returns. */
type ToolModelGateState = ReturnType<typeof useToolModelGate>

type ToolModelGateProps = {
  toolLabel: string
  children: ReactNode
}

/**
 * Hard gate: tool UI only renders once a Prompt Tools model is installed, followed by the
 * model row (which model runs, Uninstall, and Install for the other one).
 */
export function ToolModelGate({ toolLabel, children }: ToolModelGateProps) {
  const gate = useToolModelGate()

  if (gate.ready && gate.active) {
    return (
      <>
        {children}
        <InstalledToolModels gate={gate} active={gate.active} />
      </>
    )
  }

  return (
    <ToolModelGatePanel
      toolLabel={toolLabel}
      phase={gate.phase}
      models={gate.models}
      recommended={gate.recommended}
      vramBytes={gate.vramBytes}
      job={gate.job}
      speedBps={gate.speedBps}
      installError={gate.installError}
      // Install and the check each show their own failure (installError).
      onInstall={(model) => gate.install(model).catch(() => {})}
      onRetryCheck={() => gate.refresh().catch(() => {})}
    />
  )
}

/** "9.08 GB download · needs about 12 GB of GPU memory". */
function modelDetail(model: PromptToolsModelInfo): string {
  return `${formatBytes(model.downloadBytes)} download · needs about ${model.vramGb} GB of GPU memory`
}

/** The badge on the model the host recommends for this GPU. */
function RecommendedBadge({ vramBytes }: { vramBytes: number | null }) {
  return (
    <Badge variant="success" className="rounded-md text-3xs">
      {recommendedBadge(vramBytes)}
    </Badge>
  )
}

/** The warning for running `model` on this GPU, or nothing when it fits. */
function SmallGpuWarning({
  model,
  vramBytes,
}: {
  model: PromptToolsModelInfo
  vramBytes: number | null
}) {
  const warning = smallGpuWarning(model, vramBytes)
  if (!warning) return null
  return (
    <p className="flex items-start gap-1.5 text-xs text-warning-foreground">
      <TriangleAlertIcon className="mt-px size-3.5 shrink-0" aria-hidden />
      {warning}
    </p>
  )
}

/**
 * Both models as a radio group: each with its download size and GPU memory need, the
 * recommended one badged.
 */
function ModelChoice({
  models,
  vramBytes,
  value,
  onChange,
}: {
  models: PromptToolsModelInfo[]
  vramBytes: number | null
  value: PromptToolsModelId
  onChange: (model: PromptToolsModelId) => void
}) {
  const labelId = useId()
  return (
    <div className="flex flex-col gap-2">
      <ToolFieldLabel id={labelId}>Model</ToolFieldLabel>
      <RadioGroupPrimitive
        aria-labelledby={labelId}
        value={value}
        onValueChange={(next) => onChange(next as PromptToolsModelId)}
        className="grid gap-2 sm:grid-cols-2"
      >
        {models.map((model) => (
          <RadioPrimitive.Root
            key={model.id}
            value={model.id}
            nativeButton
            render={<button type="button" />}
            className={cn(
              "flex min-h-9 flex-col items-start gap-1 rounded-lg border px-3 py-2.5 text-left transition-colors",
              "focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
              value === model.id
                ? "border-primary/45 bg-primary/12"
                : "border-border bg-background/50 hover:bg-muted/40"
            )}
          >
            <span className="flex flex-wrap items-center gap-2">
              <span className="text-sm font-medium text-foreground">
                {model.name}
              </span>
              {model.recommended ? (
                <RecommendedBadge vramBytes={vramBytes} />
              ) : null}
            </span>
            <span className="text-xs text-muted-foreground">
              {modelDetail(model)}
            </span>
          </RadioPrimitive.Root>
        ))}
      </RadioGroupPrimitive>
    </div>
  )
}

function ToolModelGatePanel({
  toolLabel,
  phase,
  models,
  recommended,
  vramBytes,
  job,
  speedBps,
  installError,
  onInstall,
  onRetryCheck,
}: {
  toolLabel: string
  phase: ToolModelPhase
  models: PromptToolsModelInfo[]
  recommended: PromptToolsModelInfo | null
  vramBytes: number | null
  job: DownloadJobView | null
  speedBps: number
  installError: string | null
  onInstall: (model: PromptToolsModelId) => void
  /** Ask the host for the models again, after the first check failed. */
  onRetryCheck: () => void
}) {
  // The recommended model until the user picks the other one.
  const [picked, setPicked] = useState<PromptToolsModelId | null>(null)
  const selected =
    models.find((m) => m.id === (picked ?? recommended?.id)) ?? recommended

  if (phase === "checking") {
    return (
      <ToolSurface>
        <div className="flex items-center gap-2 px-4 py-8 text-sm text-muted-foreground">
          <Spinner className="size-4" />
          Checking model…
        </div>
      </ToolSurface>
    )
  }

  if (job && (phase === "installing" || phase === "queued")) {
    return (
      <ToolSurface>
        <div className="p-4 md:p-5">
          <SectionLabel className="mb-1">{toolLabel}</SectionLabel>
          <PromptToolsDownloadCard
            job={job}
            queued={phase === "queued"}
            speedBps={speedBps}
          />
        </div>
      </ToolSurface>
    )
  }

  return (
    <ToolSurface>
      <div className="flex flex-col gap-4 p-4 md:p-5">
        <div className="min-w-0">
          <SectionLabel className="mb-1">{toolLabel}</SectionLabel>
          <h2 className="font-heading text-sm font-semibold tracking-tight">
            Install {selected?.name ?? "a Prompt Tools model"}
          </h2>
          <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
            Required before you can use {toolLabel}. This tool stays locked
            until the model is ready. The same transfer appears on Downloads.
          </p>
        </div>
        {!isTauri() ? (
          <p className="text-sm text-destructive" role="alert">
            Prompt Tools require the desktop app.
          </p>
        ) : selected ? (
          <>
            <ModelChoice
              models={models}
              vramBytes={vramBytes}
              value={selected.id}
              onChange={setPicked}
            />
            {vramBytes == null ? (
              <p className="text-xs text-muted-foreground">
                We couldn&apos;t read your GPU memory, so the smaller model is
                recommended.
              </p>
            ) : null}
            <SmallGpuWarning model={selected} vramBytes={vramBytes} />
            <LicenseNote license={selected.license} />
            <div className="flex flex-wrap items-center gap-2">
              <Button
                type="button"
                size="sm"
                className="min-h-9 gap-1.5"
                onClick={() => onInstall(selected.id)}
              >
                <DownloadIcon className="size-3.5" />
                Install
              </Button>
            </div>
          </>
        ) : (
          // The first check failed, so there are no models to pick from yet.
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="min-h-9 gap-1.5"
              onClick={onRetryCheck}
            >
              <RotateCwIcon className="size-3.5" />
              Check again
            </Button>
          </div>
        )}
        {installError || phase === "failed" ? (
          <p className="text-sm text-destructive" role="alert">
            {installError ?? "Install failed. Try again."}
          </p>
        ) : null}
      </div>
    </ToolSurface>
  )
}

/**
 * The Prompt Tools model row under a ready tool. With both models installed it picks which
 * one the tools run (saved on the host); with one, it names it and offers the other one's
 * Install. Uninstall removes the model the tools run; both tools share it, so the confirm
 * says so, and the gate then shows the other installed model, or Install again.
 */
function InstalledToolModels({
  gate,
  active,
}: {
  gate: ToolModelGateState
  active: PromptToolsModelInfo
}) {
  const beginPromptToolsUninstall = useStudioStore(
    (s) => s.beginPromptToolsUninstall
  )
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)
  const installed = gate.models.filter((m) => m.ready)
  const notInstalled = gate.models.filter((m) => !m.ready)
  const modelName = active.name

  const uninstall = async () => {
    setUninstalling(true)
    try {
      await beginPromptToolsUninstall(active.id)
    } finally {
      setUninstalling(false)
    }
  }

  return (
    <ToolSurface>
      <div className="flex flex-col gap-3 px-4 py-3">
        <div className="flex flex-wrap items-end justify-between gap-3">
          {installed.length > 1 ? (
            <div className="flex min-w-0 flex-col gap-1">
              <ToolChipRow
                label="Model"
                options={installed.map((m) => ({ id: m.id, label: m.name }))}
                value={active.id}
                onChange={(id) => {
                  // chooseModel says why when the switch is refused.
                  gate.chooseModel(id).catch(() => {})
                }}
              />
              <p className="text-xs text-muted-foreground">
                Shared by Image to Prompt and Prompt Enhancer
              </p>
            </div>
          ) : (
            <p className="min-w-0 text-xs text-muted-foreground">
              <span className="font-medium text-foreground">{modelName}</span>{" "}
              installed · shared by Image to Prompt and Prompt Enhancer
            </p>
          )}
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="gap-1.5"
            disabled={uninstalling}
            onClick={() => setConfirmOpen(true)}
          >
            <Trash2Icon className="size-3.5" />
            {uninstalling ? "Uninstalling…" : `Uninstall ${modelName}`}
          </Button>
        </div>
        {notInstalled.map((model) => (
          <OtherModelInstall
            key={model.id}
            model={model}
            vramBytes={gate.vramBytes}
            place={gate.place}
            // The install shows its own failure (installError).
            onInstall={() => gate.install(model.id).catch(() => {})}
          />
        ))}
        {gate.installError ? (
          <p className="text-sm text-destructive" role="alert">
            {gate.installError}
          </p>
        ) : null}
      </div>
      <AlertDialog open={confirmOpen} onOpenChange={setConfirmOpen}>
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Uninstall {modelName}?</AlertDialogTitle>
            <AlertDialogDescription>
              This deletes its weight file (about{" "}
              {formatBytes(active.downloadBytes)}). Image to Prompt and Prompt
              Enhancer then use your other Qwen3.5 model, or stop working until
              you install one again.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                // The store shows the outcome, and any failure, itself.
                uninstall().catch(() => {})
              }}
            >
              Uninstall
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </ToolSurface>
  )
}

/**
 * The model that isn't installed yet, with its size, GPU memory need, badge and warning,
 * and its Install. While a Prompt Tools download is queued or running, Install waits for it.
 */
function OtherModelInstall({
  model,
  vramBytes,
  place,
  onInstall,
}: {
  model: PromptToolsModelInfo
  vramBytes: number | null
  place: "active" | "queued" | null
  onInstall: () => void
}) {
  return (
    <div className="flex flex-col gap-1.5 border-t border-border pt-3">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="flex flex-wrap items-center gap-2 text-xs">
            <span className="font-medium text-foreground">{model.name}</span>
            {model.recommended ? (
              <RecommendedBadge vramBytes={vramBytes} />
            ) : null}
          </span>
          <span className="text-xs text-muted-foreground">
            {modelDetail(model)}
          </span>
          <LicenseNote license={model.license} />
        </div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="gap-1.5"
          disabled={place !== null}
          onClick={onInstall}
        >
          <DownloadIcon className="size-3.5" />
          {place === "active"
            ? "Installing…"
            : place === "queued"
              ? "Queued…"
              : `Install ${model.name}`}
        </Button>
      </div>
      <SmallGpuWarning model={model} vramBytes={vramBytes} />
    </div>
  )
}

/**
 * The Prompt Tools model download: the same card Downloads shows for this job (with Pause,
 * Resume and Cancel), or a Queued row. Also shown by the Chat gate, which shares the model.
 */
export function PromptToolsDownloadCard({
  job,
  queued,
  speedBps,
}: {
  job: DownloadJobView
  queued: boolean
  speedBps: number
}) {
  if (queued) {
    return (
      <div className="overflow-hidden rounded-2xl border border-border/60 bg-card/40">
        <div className="flex items-center justify-between gap-3 px-4 py-3.5">
          <p className="truncate font-mono text-sm font-medium">{job.title}</p>
          <SectionLabel mono as="span" className="shrink-0">
            Queued
          </SectionLabel>
        </div>
      </div>
    )
  }

  return (
    <DownloadActiveJob
      as="div"
      active={job}
      speedBps={speedBps}
      onPause={(id) =>
        void pauseDownload(id).catch((e: unknown) =>
          notifyHostError(e, "Could not pause")
        )
      }
      onResume={(id) =>
        void resumeDownload(id).catch((e: unknown) =>
          notifyHostError(e, "Could not resume")
        )
      }
      onCancel={(id) =>
        void cancelDownload(id).catch((e: unknown) =>
          notifyHostError(e, "Could not cancel")
        )
      }
    />
  )
}
