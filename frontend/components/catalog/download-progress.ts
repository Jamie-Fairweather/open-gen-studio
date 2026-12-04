import { MIN_ETA_SPEED_BPS } from "@/lib/download-thresholds"
import { formatBytes, formatEta } from "@/lib/format"
import type {
  DownloadJobView,
  DownloadStatus,
  DownloadStepView,
} from "@/lib/host"

/**
 * Soften technical install status lines (git SHAs, repo folder names) for UI.
 * Keeps already-plain messages unchanged.
 */
export function friendlyInstallStatus(
  message: string | null | undefined
): string | null {
  if (message == null) return null
  const m = message.trim()
  if (!m) return null
  // Drop power-user restart advice (noise on first-run / mid-install).
  if (/restart\s+ComfyUI/i.test(m)) {
    const cleaned = m
      .replace(/\s*[—\-]\s*restart\s+ComfyUI.*$/i, "")
      .replace(/\s+ready at\s+[0-9a-f]{7,40}\b/i, " ready")
      .trim()
    return cleaned || "Extensions ready"
  }
  if (/to pin\s+[0-9a-f]/i.test(m) || /Updating\s+ComfyUI-/i.test(m)) {
    return "Installing extensions…"
  }
  if (/Visual C\+\+|VCRUNTIME/i.test(m)) {
    return "Installing system runtime…"
  }
  // The runtime only gets pip ready; it installs no packages of its own.
  if (/Bootstrapping pip/i.test(m) || /Preparing pip/i.test(m)) {
    return "Preparing Python…"
  }
  if (/Python packages/i.test(m)) {
    return /ready/i.test(m)
      ? "Python packages ready"
      : "Installing Python packages…"
  }
  if (/Python dependencies/i.test(m)) {
    return "Installing Python dependencies…"
  }
  if (/Ensuring\s+ComfyUI-/i.test(m) || /custom node/i.test(m)) {
    return /ready/i.test(m) ? "Extensions ready" : "Installing extensions…"
  }
  // "ComfyUI-Foo ready at abc1234" → drop the hash noise
  const withoutSha = m.replace(/\s+ready at\s+[0-9a-f]{7,40}\b/i, " ready")
  if (withoutSha !== m) return withoutSha
  return m
}

/** UI label for a download job or step status (`done` → Ready). */
export function statusLabel(status: DownloadStatus): string {
  switch (status) {
    case "done":
      return "Ready"
    case "error":
      return "Failed"
    case "cancelled":
      return "Cancelled"
    case "paused":
      return "Paused"
    case "running":
      return "Running"
    case "queued":
      return "Waiting"
  }
}

/** Transfer percent from job totals; null while a non-http step is active. */
export function jobPct(job: DownloadJobView): number | null {
  const active = job.steps.find(
    (s) => s.status === "running" || s.status === "paused"
  )
  // Non-transfer steps (extract/configure/Python) stay indeterminate —
  // don't keep showing the finished download %.
  if (active && active.stepKind !== "http") return null
  if (job.total != null && job.total > 0) {
    return Math.min(100, (job.downloaded / job.total) * 100)
  }
  if (active?.bytesTotal && active.bytesTotal > 0) {
    return Math.min(100, (active.bytesDone / active.bytesTotal) * 100)
  }
  return null
}

/**
 * Whole-number percent string, clamped to 0–100. Rounds down, so 99.6% never reads as
 * 100% before the work is done, and the number doesn't flicker with every few bytes.
 */
export function formatPct(pct: number): string {
  return `${Math.floor(Math.min(100, Math.max(0, pct)))}%`
}

/** Parse "Extracting… 20%" style progress from the live status line. */
export function detailPct(detail: string | null | undefined): number | null {
  if (!detail) return null
  const m = detail.match(/(\d+(?:\.\d+)?)\s*%/)
  if (!m) return null
  const n = Number(m[1])
  return Number.isFinite(n) ? Math.min(100, Math.max(0, n)) : null
}

/** Glyph for a download step: done, error, live, or pending. */
export function stepStatusIcon(status: DownloadStatus) {
  if (status === "done") return "✓"
  if (status === "error") return "!"
  if (status === "running" || status === "paused") return "●"
  return "○"
}

/** The step a job is working on (running, or paused mid-way), if any. */
export function activeStepOf(
  job: Pick<DownloadJobView, "steps"> | null | undefined
): DownloadStepView | undefined {
  return job?.steps.find((s) => s.status === "running" || s.status === "paused")
}

/** A live status line without its trailing percent ("Extracting… 20%" → "Extracting…"). */
export function withoutTrailingPct(detail: string | null | undefined): string {
  return detail?.replace(/\s*\d+(?:\.\d+)?\s*%\s*$/, "").trim() ?? ""
}

/**
 * How far a step's running hash check is, 0–100 (bytes read / file size), or null when
 * the step isn't checking a file.
 */
export function checkPct(
  step: Pick<DownloadStepView, "checking"> | null | undefined
): number | null {
  const check = step?.checking
  if (!check) return null
  return check.size > 0 ? Math.min(100, (check.checked / check.size) * 100) : 0
}

/**
 * "Checking model.safetensors… 37%" while a step reads a file back to check it against
 * its pinned hash (a finished download, or the ComfyUI archive before Extract), so a big
 * file's check doesn't look like a download frozen at 100%. Null when no check runs.
 */
export function checkingLine(
  step: Pick<DownloadStepView, "checking"> | null | undefined
): string | null {
  const pct = checkPct(step)
  if (pct == null || !step?.checking) return null
  return `Checking ${step.checking.file}… ${formatPct(pct)}`
}

/**
 * The bytes line under a job's progress bar: "1.2 GB / 4 GB · 12 MB/s · ETA 3m", or
 * "Preparing…" before the first byte, or the check line once the file is being checked.
 * Null while the active step is not a download (extract, configure, Python), so the caller
 * shows its own work label. Speed and ETA show only while bytes are moving; a stalled
 * transfer says so instead.
 */
export function transferLine(
  job: DownloadJobView | null | undefined,
  speedBps: number,
  { stalled = false }: { stalled?: boolean } = {}
): string | null {
  const step = activeStepOf(job)
  if (!job || step?.stepKind !== "http") return null
  // No bytes arrive while the file is read back, so no speed, ETA or "stalled" either.
  const checking = checkingLine(step)
  if (checking) return checking
  const bytesDone = job.total != null ? job.downloaded : step.bytesDone
  const bytesTotal = job.total ?? step.bytesTotal ?? null
  const remain =
    bytesTotal != null && bytesTotal > bytesDone ? bytesTotal - bytesDone : 0
  const transferring = job.status === "running"
  const rate =
    transferring && stalled
      ? " · stalled, waiting for data…"
      : transferring && speedBps > MIN_ETA_SPEED_BPS && remain > 0
        ? ` · ${formatBytes(speedBps)}/s · ETA ${formatEta(remain / speedBps)}`
        : ""
  if (bytesTotal != null) {
    return `${formatBytes(bytesDone)} / ${formatBytes(bytesTotal)}${rate}`
  }
  return bytesDone > 0 ? `${formatBytes(bytesDone)}${rate}` : "Preparing…"
}
