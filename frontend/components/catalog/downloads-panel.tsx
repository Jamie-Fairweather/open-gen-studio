"use client"

import type { ReactNode } from "react"
import type { DownloadJobView, DownloadSnapshot } from "@/lib/host"
import {
  StudioPanel,
  StudioPanelBody,
  StudioPanelHeader,
} from "@/components/shell"
import { SectionLabel } from "@/components/shell/section-label"
import { DownloadActiveJob } from "./download-active-job"
import { DownloadHistoryList } from "./download-history-list"
import { DownloadQueueList } from "./download-queue-list"
import { TransferRail } from "./transfer-rail"

type DownloadsPanelProps = {
  snapshot: DownloadSnapshot
  /** Smoothed bytes/sec for the active transfer (0 when unknown). */
  speedBps?: number
  /** No bytes have arrived for a while: show "stalled" instead of speed and ETA. */
  stalled?: boolean
  /** Live status line for non-transfer steps (e.g. extract progress). */
  activeDetail?: string | null
  /** Optional notice above the queue (e.g. missing provider keys). */
  banner?: ReactNode
  onPause: (jobId: string) => void
  onResume: (jobId: string) => void
  onCancel: (jobId: string) => void
  /** Start a failed or cancelled job again (Retry in history). */
  onRetry?: (job: DownloadJobView) => void
  /** Drop every finished job from history. */
  onClearHistory?: () => void
}

/**
 * The header line: what runs now, then how many wait and how many are paused, else how
 * many finished recently.
 */
export function downloadsStatusLine({
  snapshot,
  activeDetail = null,
  stalled = false,
}: {
  snapshot: DownloadSnapshot
  activeDetail?: string | null
  stalled?: boolean
}): string {
  const { active, paused, queued, history } = snapshot
  const parts: string[] = []
  if (active) {
    const step = active.steps.find(
      (s) => s.status === "running" || s.status === "paused"
    )
    parts.push(
      step?.checking
        ? "Checking"
        : step?.stepKind === "http"
          ? stalled
            ? "Stalled"
            : "Transferring"
          : activeDetail?.trim() || (step ? `${step.label}…` : "Working…")
    )
  }
  if (queued.length > 0) parts.push(`${queued.length} waiting`)
  if (paused.length > 0) parts.push(`${paused.length} paused`)
  if (parts.length > 0) return parts.join(" · ")
  return history.length > 0 ? `${history.length} recent` : "Idle"
}

/** Downloads tab: the running transfer, paused and waiting jobs, and recent history. */
export function DownloadsPanel({
  snapshot,
  speedBps = 0,
  stalled = false,
  activeDetail = null,
  banner = null,
  onPause,
  onResume,
  onCancel,
  onRetry,
  onClearHistory,
}: DownloadsPanelProps) {
  const { active, paused, queued, history } = snapshot
  const empty =
    !active &&
    paused.length === 0 &&
    queued.length === 0 &&
    history.length === 0
  const pendingCount = (active ? 1 : 0) + queued.length

  return (
    <StudioPanel>
      <StudioPanelHeader
        title="Downloads"
        description={downloadsStatusLine({ snapshot, activeDetail, stalled })}
      />

      <StudioPanelBody>
        {banner}
        {empty ? (
          <div className="flex flex-1 flex-col justify-center gap-10 py-6">
            <div className="space-y-4">
              <div className="flex items-end justify-between gap-4">
                <SectionLabel mono>Transfer</SectionLabel>
                <p className="font-mono text-2xs text-muted-foreground/80 tabular-nums">
                  0 B / -
                </p>
              </div>
              <TransferRail value={0} label="Download progress" idle />
              <p className="font-mono text-2xs text-muted-foreground/80">
                Waiting for a model download
              </p>
            </div>

            <div className="max-w-md space-y-3">
              <h2 className="text-xl font-medium tracking-tight md:text-2xl">
                Nothing in the queue
              </h2>
              <p className="text-sm leading-relaxed text-muted-foreground">
                Installs persist across restarts. Pause anytime - partial files
                resume where they left off.
              </p>
            </div>
          </div>
        ) : (
          <ul className="flex flex-col gap-3 pb-4">
            {active ? (
              <DownloadActiveJob
                active={active}
                pendingCount={pendingCount}
                speedBps={speedBps}
                stalled={stalled}
                activeDetail={activeDetail}
                onPause={onPause}
                onResume={onResume}
                onCancel={onCancel}
              />
            ) : null}
            {/* Paused first: they only move again when the user resumes them. */}
            <DownloadQueueList
              queued={[...paused, ...queued]}
              onResume={onResume}
              onCancel={onCancel}
            />
            <DownloadHistoryList
              history={history}
              onRetry={onRetry}
              onClear={onClearHistory}
            />
          </ul>
        )}
      </StudioPanelBody>
    </StudioPanel>
  )
}
