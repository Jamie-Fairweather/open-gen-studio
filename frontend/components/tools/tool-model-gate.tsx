"use client"

import { DownloadIcon, Trash2Icon } from "lucide-react"
import { useEffect, useRef, useState, type ReactNode } from "react"
import { isPromptToolsJob } from "@/lib/catalog-install"
import { useStudioStore } from "@/components/studio/store"
import { DownloadActiveJob } from "@/components/catalog/download-active-job"
import { ToolSurface } from "@/components/tools/tool-shell"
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
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import {
  cancelDownload,
  isTauri,
  listPromptToolsModels,
  pauseDownload,
  resumeDownload,
  type DownloadJobView,
  type PromptToolsModelInfo,
  type PromptToolsModels,
} from "@/lib/host"
import { explainError } from "@/lib/explain-error"
import { formatBytes } from "@/lib/format"
import { notifyHostError } from "@/lib/host-error"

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
    } catch (e) {
      setCheckFailed(true)
      setInstallError(plainError(e, "Couldn't check the model"))
    }
  }

  useEffect(() => {
    // Defer so setState in refresh() is not synchronous in the effect body. refresh()
    // shows its own failure (installError), so it never rejects.
    queueMicrotask(() => void refresh())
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
      queueMicrotask(() => void refresh())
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

  const install = async () => {
    setInstallError(null)
    setRetriedJobId(failedJob?.id ?? null)
    try {
      await beginPromptToolsInstall(models?.recommended ?? "qwen3.5-4b")
    } catch (e) {
      // The store already showed a toast; keep the reason next to the button too.
      setInstallError(plainError(e, "Install failed"))
    }
  }

  return {
    phase,
    ready,
    /** The model the tools run; null until one is installed. */
    active,
    /** The model Install gets: the one that suits this GPU. */
    recommended,
    job: matched?.job ?? null,
    place: matched?.place ?? null,
    speedBps: downloadSpeedBps,
    /** Why the last check, queue or download failed; null when nothing failed. */
    installError: error,
    install,
    refresh,
  }
}

type ToolModelGateProps = {
  toolLabel: string
  children: ReactNode
}

/**
 * Hard gate: tool UI only renders once a Prompt Tools model is installed, followed by that
 * model with its Uninstall.
 */
export function ToolModelGate({ toolLabel, children }: ToolModelGateProps) {
  const gate = useToolModelGate()

  if (gate.ready && gate.active) {
    return (
      <>
        {children}
        <InstalledToolModel model={gate.active} />
      </>
    )
  }

  return (
    <ToolModelGatePanel
      toolLabel={toolLabel}
      phase={gate.phase}
      model={gate.recommended}
      job={gate.job}
      speedBps={gate.speedBps}
      installError={gate.installError}
      onInstall={() => void gate.install()}
    />
  )
}

function ToolModelGatePanel({
  toolLabel,
  phase,
  model,
  job,
  speedBps,
  installError,
  onInstall,
}: {
  toolLabel: string
  phase: ToolModelPhase
  model: PromptToolsModelInfo | null
  job: DownloadJobView | null
  speedBps: number
  installError: string | null
  onInstall: () => void
}) {
  const modelName = model?.name ?? "Prompt Tools model"
  const description = model
    ? `Required before you can use ${toolLabel}: a ${formatBytes(model.downloadBytes)} download that needs about ${model.vramGb} GB of GPU memory, picked for your GPU.`
    : `Required before you can use ${toolLabel}.`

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
            Install {modelName}
          </h2>
          <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
            {description} This tool stays locked until the model is ready. The
            same transfer appears on Downloads.
          </p>
        </div>
        {!isTauri() ? (
          <p className="text-sm text-destructive" role="alert">
            Prompt Tools require the desktop app.
          </p>
        ) : (
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="sm"
              className="min-h-9 gap-1.5"
              onClick={onInstall}
            >
              <DownloadIcon className="size-3.5" />
              Install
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
 * The Prompt Tools model the tools run and its Uninstall. Both tools share the model, so
 * the confirm says so; once it is gone the gate shows the other installed model, or
 * Install again.
 */
function InstalledToolModel({ model }: { model: PromptToolsModelInfo }) {
  const beginPromptToolsUninstall = useStudioStore(
    (s) => s.beginPromptToolsUninstall
  )
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)
  const modelName = model.name

  const uninstall = async () => {
    setUninstalling(true)
    try {
      await beginPromptToolsUninstall(model.id)
    } finally {
      setUninstalling(false)
    }
  }

  return (
    <ToolSurface>
      <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
        <p className="min-w-0 text-xs text-muted-foreground">
          <span className="font-medium text-foreground">{modelName}</span>{" "}
          installed · shared by Image to Prompt and Prompt Enhancer
        </p>
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="gap-1.5"
          disabled={uninstalling}
          onClick={() => setConfirmOpen(true)}
        >
          <Trash2Icon className="size-3.5" />
          {uninstalling ? "Uninstalling…" : "Uninstall model"}
        </Button>
      </div>
      <AlertDialog open={confirmOpen} onOpenChange={setConfirmOpen}>
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Uninstall {modelName}?</AlertDialogTitle>
            <AlertDialogDescription>
              This deletes its weight file (about{" "}
              {formatBytes(model.downloadBytes)}). Image to Prompt and Prompt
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

/** The tool's model download: the same card Downloads shows for this job, or a Queued row. */
function PromptToolsDownloadCard({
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
