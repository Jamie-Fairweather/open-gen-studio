"use client"

import { useEffect, useState } from "react"
import { blueprintIdOf } from "@/lib/catalog-install"
import { Button } from "@/components/ui/button"
import {
  activeStepOf,
  checkingLine,
  detailPct,
  formatPct,
  friendlyInstallStatus,
  transferLine,
  withoutTrailingPct,
} from "@/components/catalog/download-progress"
import {
  DownloadStepList,
  TransferSummary,
} from "@/components/catalog/download-progress-view"
import { FirstRunHostErrorAlert } from "@/components/shell/first-run-error-alert"
import { currentOrLatestJob, firstRunInstallProgress } from "@/lib/first-run"
import { getBlueprint } from "@/lib/host/blueprints"
import type {
  BlueprintDetail,
  DownloadJobView,
  DownloadSnapshot,
  DownloadStepView,
  PromptToolsModelId,
  PromptToolsModelInfo,
} from "@/lib/host"

/** The runtime job's steps (`download_manager::plan::runtime_steps`): ComfyUI only. */
const COMFY_FALLBACK_LABELS = [
  "Download ComfyUI",
  "Extract",
  "Configure",
  "Prepare Python",
] as const

function fallbackComfySteps(status: "done" | "queued"): DownloadStepView[] {
  return COMFY_FALLBACK_LABELS.map((label, idx) => ({
    id: `comfy-fallback-${idx}`,
    idx,
    stepKind: idx === 0 ? "http" : "action",
    label,
    status,
    bytesDone: 0,
    bytesTotal: null,
    error: null,
    checking: null,
  }))
}

function comfySteps(
  job: DownloadJobView | null,
  comfyReady: boolean
): DownloadStepView[] {
  if (job?.steps.length) return job.steps
  return fallbackComfySteps(comfyReady ? "done" : "queued")
}

/** Placeholder steps from blueprint detail until the download job is enqueued. */
export function previewBlueprintSteps(
  detail: Pick<BlueprintDetail, "id" | "name" | "models" | "modelCount">
): DownloadStepView[] {
  const models = (detail.models ?? []).filter(
    (m) => m.url != null && m.url.trim() !== "" && m.filename.trim() !== ""
  )
  if (models.length > 0) {
    return models.map((m, idx) => ({
      id: `blueprint-preview-${m.filename}`,
      idx,
      stepKind: "http",
      label: m.filename,
      status: "queued",
      bytesDone: 0,
      bytesTotal: null,
      error: null,
      checking: null,
    }))
  }
  if (detail.modelCount > 0) {
    return Array.from({ length: detail.modelCount }, (_, idx) => ({
      id: `blueprint-preview-model-${idx}`,
      idx,
      stepKind: "http",
      label: `Download model ${idx + 1}`,
      status: "queued",
      bytesDone: 0,
      bytesTotal: null,
      error: null,
      checking: null,
    }))
  }
  return [
    {
      id: `blueprint-preview-${detail.id}`,
      idx: 0,
      stepKind: "action",
      label: `Install ${detail.name}`,
      status: "queued",
      bytesDone: 0,
      bytesTotal: null,
      error: null,
      checking: null,
    },
  ]
}

/**
 * Placeholder step for the chat model until its download job is enqueued: its one file,
 * sized from the Prompt Tools model list when that has loaded.
 */
export function previewChatModelSteps(
  id: PromptToolsModelId,
  model: PromptToolsModelInfo | null
): DownloadStepView[] {
  return [
    {
      id: `chat-model-preview-${id}`,
      idx: 0,
      stepKind: "http",
      label: model?.name ?? id,
      status: "queued",
      bytesDone: 0,
      bytesTotal: model?.downloadBytes ?? null,
      error: null,
      checking: null,
    },
  ]
}

/** First-run install rail props: download snapshot, blueprint, and retry ownership. */
export type FirstRunInstallProgressProps = {
  snapshot: DownloadSnapshot
  blueprintId: string | null
  /** The chat model setup installs too (Chat mode on), or null / left out for none. */
  chatModelId?: PromptToolsModelId | null
  /** That chat model's row in the Prompt Tools model list, for its preview step. */
  chatModel?: PromptToolsModelInfo | null
  comfyReady: boolean
  speedBps: number
  runtimeMessage: string | null
  error: string | null
  onRetry: () => void
  /** When true, Retry is owned by the parent footer. */
  hideRetry?: boolean
}

/**
 * First-run install rail: merges the runtime, blueprint and (with Chat on) chat model
 * jobs, using preview steps until a model job exists. One bar covers them all
 * (`firstRunInstallProgress`), in whole percents.
 */
export function FirstRunInstallProgress({
  snapshot,
  blueprintId,
  chatModelId = null,
  chatModel = null,
  comfyReady,
  speedBps,
  runtimeMessage,
  error,
  onRetry,
  hideRetry = false,
}: FirstRunInstallProgressProps) {
  const runtimeJob = currentOrLatestJob(snapshot, (j) => j.kind === "runtime")
  const blueprintJob = blueprintId
    ? currentOrLatestJob(
        snapshot,
        (j) => j.kind === "blueprint" && blueprintIdOf(j) === blueprintId
      )
    : null
  const isChatModelJob = (j: DownloadJobView) =>
    chatModelId != null &&
    j.spec.kind === "prompt-tools" &&
    j.spec.provider === chatModelId
  const chatModelJob = chatModelId
    ? currentOrLatestJob(snapshot, isChatModelJob)
    : null

  const needsPreview = Boolean(blueprintId && !blueprintJob?.steps.length)
  const [blueprintPreview, setBlueprintPreview] = useState<{
    id: string
    steps: DownloadStepView[]
  } | null>(null)

  useEffect(() => {
    if (!needsPreview || !blueprintId) return
    let cancelled = false
    void getBlueprint(blueprintId)
      .then((detail) => {
        if (!cancelled) {
          setBlueprintPreview({
            id: blueprintId,
            steps: previewBlueprintSteps(detail),
          })
        }
      })
      .catch(() => {
        if (!cancelled) {
          setBlueprintPreview({
            id: blueprintId,
            steps: previewBlueprintSteps({
              id: blueprintId,
              name: blueprintId,
              models: [],
              modelCount: 0,
            }),
          })
        }
      })
    return () => {
      cancelled = true
    }
  }, [needsPreview, blueprintId])

  const runtimeSteps = comfySteps(runtimeJob, comfyReady)
  const blueprintSteps = blueprintJob?.steps.length
    ? blueprintJob.steps
    : needsPreview && blueprintPreview?.id === blueprintId
      ? blueprintPreview.steps
      : []
  const chatModelSteps = chatModelJob?.steps.length
    ? chatModelJob.steps
    : chatModelId
      ? previewChatModelSteps(chatModelId, chatModel)
      : []
  const combined = [
    ...runtimeSteps.map((s) => ({ step: s, key: `runtime:${s.id}` })),
    ...blueprintSteps.map((s) => ({ step: s, key: `blueprint:${s.id}` })),
    ...chatModelSteps.map((s) => ({ step: s, key: `chat-model:${s.id}` })),
  ]

  const activeJob =
    snapshot.active &&
    (snapshot.active.kind === "runtime" ||
      (snapshot.active.kind === "blueprint" &&
        blueprintIdOf(snapshot.active) === blueprintId) ||
      isChatModelJob(snapshot.active))
      ? snapshot.active
      : !comfyReady
        ? runtimeJob
        : (blueprintJob ?? chatModelJob)

  const activeStep = activeStepOf(activeJob)
  // Live backend line — used for % sub-progress (extract), not as the title.
  // Sub-tasks (e.g. node install chatter) can race ahead of the active step.
  const activeDetail =
    activeJob?.kind === "runtime" &&
    activeStep &&
    activeStep.stepKind !== "http"
      ? friendlyInstallStatus(runtimeMessage)
      : null
  const detailProgress = detailPct(activeDetail)
  const paused = activeJob?.status === "paused"
  const progress = firstRunInstallProgress({
    runtimeSteps,
    blueprintSteps,
    chatModelSteps,
    runtimeDetailPct: detailProgress,
  })
  // Keep the title on the active step label so it matches the list. Only show
  // the live message when it carries % progress for that same step.
  const stepLabel = activeStep ? `${activeStep.label}…` : null
  const workLabel =
    checkingLine(activeStep) ||
    (detailProgress != null ? withoutTrailingPct(activeDetail) : null) ||
    stepLabel ||
    (comfyReady ? "Starting blueprint install…" : "Starting ComfyUI install…")

  return (
    <div className="w-full max-w-md space-y-4 text-left">
      <TransferSummary
        value={progress.pct}
        label="Install progress"
        working={progress.working && !paused && !error}
        detail={transferLine(activeJob, speedBps) ?? workLabel}
        status={
          error
            ? "Failed"
            : paused
              ? `Paused · ${formatPct(progress.pct)}`
              : formatPct(progress.pct)
        }
      />

      {error ? (
        <FirstRunHostErrorAlert error={error} fallbackTitle="Install failed" />
      ) : null}

      {combined.length > 0 ? (
        <DownloadStepList
          items={combined}
          activeJob={activeJob}
          activeDetail={activeDetail}
          numbered
        />
      ) : null}

      {error && !hideRetry ? (
        <div className="flex justify-center pt-1">
          <Button type="button" onClick={onRetry}>
            Retry
          </Button>
        </div>
      ) : null}
    </div>
  )
}
