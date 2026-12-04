"use client"

import { DownloadIcon, PauseIcon, PlayIcon, XIcon } from "lucide-react"
import { useEffect, useRef, useState, type ReactNode } from "react"
import { isPromptToolsJob } from "@/lib/catalog-install"
import { useStudioStore } from "@/components/studio/store"
import { ToolSurface } from "@/components/tools/tool-shell"
import { Button } from "@/components/ui/button"
import {
  Progress,
  ProgressIndicator,
  ProgressTrack,
} from "@/components/ui/progress"
import { Spinner } from "@/components/ui/spinner"
import {
  cancelDownload,
  isTauri,
  listPromptToolWeights,
  pauseDownload,
  resumeDownload,
  type DownloadJobView,
  type PromptToolWeightInfo,
} from "@/lib/host"
import { MIN_ETA_SPEED_BPS } from "@/lib/download-thresholds"
import { formatBytes, formatEta } from "@/lib/format"
import { explainError } from "@/lib/explain-error"
import { notifyHostError } from "@/lib/host-error"
import { cn } from "@/lib/utils"

/** Prompt-tool weight readiness: checking, missing, installing, queued, ready, or failed. */
export type ToolModelPhase =
  "checking" | "missing" | "installing" | "queued" | "ready" | "failed"

/** A host or download error as the panel says it: plain words and a next step, like its toast. */
function plainError(e: unknown, title: string): string {
  const { message, action } = explainError(e, title)
  return `${message} ${action}`
}

function jobPct(job: DownloadJobView): number | null {
  if (job.total != null && job.total > 0) {
    return Math.min(100, (job.downloaded / job.total) * 100)
  }
  const active = job.steps.find(
    (s) => s.status === "running" || s.status === "paused"
  )
  if (active?.bytesTotal && active.bytesTotal > 0) {
    return Math.min(100, (active.bytesDone / active.bytesTotal) * 100)
  }
  if (active && active.stepKind !== "http") return null
  return null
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

/**
 * Track prompt-tool weight readiness and the shared install job. Tool UI stays locked until
 * ready. The answer is kept in the store, so a later visit shows the tool at once while a
 * quiet re-check runs; only the very first check shows "Checking model…".
 */
export function useToolModelGate(providerId: string) {
  const downloadSnapshot = useStudioStore((s) => s.downloadSnapshot)
  const downloadSpeedBps = useStudioStore((s) => s.downloadSpeedBps)
  const beginPromptToolsInstall = useStudioStore(
    (s) => s.beginPromptToolsInstall
  )
  const weights = useStudioStore((s) => s.promptToolWeights)
  const setWeights = useStudioStore((s) => s.setPromptToolWeights)
  const [installError, setInstallError] = useState<string | null>(null)
  // The failed download the user already answered with Install, so its error goes away
  // while the new job is being queued.
  const [retriedJobId, setRetriedJobId] = useState<string | null>(null)
  const [checkFailed, setCheckFailed] = useState(false)

  const weight: PromptToolWeightInfo | null = weights
    ? (weights.find((w) => w.provider === providerId) ?? weights[0] ?? null)
    : null
  // Only before the first answer; a failed first check shows its error instead.
  const checking = weights === null && !checkFailed

  const refresh = async () => {
    if (!isTauri()) {
      setWeights([])
      return
    }
    try {
      setWeights(await listPromptToolWeights())
    } catch (e) {
      setCheckFailed(true)
      setInstallError(plainError(e, "Couldn't check the model"))
    }
  }

  useEffect(() => {
    // Defer so setState in refresh() is not synchronous in the effect body. refresh()
    // shows its own failure (installError), so it never rejects.
    queueMicrotask(() => void refresh())
    // eslint-disable-next-line react-hooks/exhaustive-deps -- provider-scoped mount refresh
  }, [providerId])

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

  const ready = Boolean(weight?.ready)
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
      await beginPromptToolsInstall(providerId)
    } catch (e) {
      // The store already showed a toast; keep the reason next to the button too.
      setInstallError(plainError(e, "Install failed"))
    }
  }

  return {
    phase,
    ready,
    weight,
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
  providerId: string
  toolLabel: string
  children: ReactNode
}

/** Hard gate: tool UI only renders when the provider model is ready. */
export function ToolModelGate({
  providerId,
  toolLabel,
  children,
}: ToolModelGateProps) {
  const gate = useToolModelGate(providerId)

  if (gate.ready) return children

  return (
    <ToolModelGatePanel
      toolLabel={toolLabel}
      phase={gate.phase}
      weight={gate.weight}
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
  weight,
  job,
  speedBps,
  installError,
  onInstall,
}: {
  toolLabel: string
  phase: ToolModelPhase
  weight: PromptToolWeightInfo | null
  job: DownloadJobView | null
  speedBps: number
  installError: string | null
  onInstall: () => void
}) {
  const modelName = weight?.name ?? "Prompt Tools model"
  const description =
    weight?.description ?? `Required before you can use ${toolLabel}.`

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
          <p className="mb-1 text-xs font-medium tracking-wide text-muted-foreground uppercase">
            {toolLabel}
          </p>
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
          <p className="mb-1 text-xs font-medium tracking-wide text-muted-foreground uppercase">
            {toolLabel}
          </p>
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

/** Same transfer language as Downloads panel — one job, second viewpoint. */
function PromptToolsDownloadCard({
  job,
  queued,
  speedBps,
}: {
  job: DownloadJobView
  queued: boolean
  speedBps: number
}) {
  const pct = jobPct(job)
  const activeStep = job.steps.find(
    (s) => s.status === "running" || s.status === "paused"
  )
  const bytesDone =
    job.total != null ? job.downloaded : (activeStep?.bytesDone ?? 0)
  const bytesTotal = job.total ?? activeStep?.bytesTotal ?? null
  const remain =
    bytesTotal != null && speedBps > 0 ? (bytesTotal - bytesDone) / speedBps : 0
  const etaLabel =
    job.status === "running" && speedBps > MIN_ETA_SPEED_BPS && remain > 0
      ? ` · ${formatEta(remain)}`
      : ""

  if (queued) {
    return (
      <div className="overflow-hidden rounded-2xl border border-border/60 bg-card/40">
        <div className="flex items-center justify-between gap-3 px-4 py-3.5">
          <p className="truncate font-mono text-sm font-medium">{job.title}</p>
          <span className="shrink-0 font-mono text-[11px] text-muted-foreground uppercase">
            Queued
          </span>
        </div>
      </div>
    )
  }

  return (
    <div className="overflow-hidden rounded-2xl border border-primary/30 bg-card/80">
      <div className="space-y-4 p-4">
        <div className="flex items-center justify-between gap-3">
          <div className="min-w-0">
            <p className="flex items-center gap-1.5 truncate font-mono text-sm font-medium">
              {job.status === "paused" ? (
                <PauseIcon className="size-3.5 shrink-0 text-primary" />
              ) : (
                <Spinner className="size-3.5 shrink-0 text-primary" />
              )}
              {job.title}
            </p>
          </div>
          <div className="flex shrink-0 gap-2">
            {job.status === "paused" ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="rounded-full before:hidden"
                onClick={() =>
                  void resumeDownload(job.id).catch((e: unknown) =>
                    notifyHostError(e, "Could not resume")
                  )
                }
              >
                <PlayIcon />
                Resume
              </Button>
            ) : (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="rounded-full before:hidden"
                onClick={() =>
                  void pauseDownload(job.id).catch((e: unknown) =>
                    notifyHostError(e, "Could not pause")
                  )
                }
              >
                <PauseIcon />
                Pause
              </Button>
            )}
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="rounded-full before:hidden"
              onClick={() =>
                void cancelDownload(job.id).catch((e: unknown) =>
                  notifyHostError(e, "Could not cancel")
                )
              }
            >
              <XIcon />
              Cancel
            </Button>
          </div>
        </div>

        <div className="space-y-2">
          <div className="relative">
            <Progress value={pct ?? 0} className="gap-0">
              <ProgressTrack
                className={cn(
                  "h-3 rounded-full bg-white/[0.06]",
                  pct == null && "border border-white/[0.06]"
                )}
              >
                <ProgressIndicator
                  className={cn(
                    "rounded-full",
                    pct == null ? "opacity-0" : "duration-300"
                  )}
                />
              </ProgressTrack>
            </Progress>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 font-mono text-[11px] text-muted-foreground tabular-nums">
            <span>
              {bytesTotal != null
                ? `${formatBytes(bytesDone)} / ${formatBytes(bytesTotal)}${etaLabel}`
                : bytesDone > 0
                  ? `${formatBytes(bytesDone)}${etaLabel}`
                  : activeStep?.stepKind === "http"
                    ? "Preparing…"
                    : "Working…"}
            </span>
            <span className="text-foreground/85">
              {pct != null ? `${Math.min(100, pct).toFixed(2)}%` : "-"}
            </span>
          </div>
        </div>

        {job.steps.length > 1 ? (
          <ul className="space-y-1.5 border-t border-border/50 pt-3">
            {job.steps.map((step) => {
              const isActive =
                step.status === "running" || step.status === "paused"
              return (
                <li
                  key={step.id}
                  className={cn(
                    "flex items-center justify-between gap-3 font-mono text-[11px]",
                    isActive
                      ? "text-foreground"
                      : step.status === "done"
                        ? "text-muted-foreground"
                        : "text-muted-foreground/80"
                  )}
                >
                  <span className="min-w-0 truncate">{step.label}</span>
                  <span className="shrink-0 tabular-nums">
                    {step.status === "done"
                      ? "Ready"
                      : step.status === "error"
                        ? "Failed"
                        : isActive
                          ? "Running"
                          : "Waiting"}
                  </span>
                </li>
              )
            })}
          </ul>
        ) : null}
      </div>
    </div>
  )
}
