import type { DownloadStepView } from "@/lib/host"

/**
 * Share of the setup bar ComfyUI's install fills; the model downloads (the Blueprint, and
 * the chat model with Chat mode on) fill the rest.
 * ComfyUI is a smaller download than a Blueprint, but its extract and Python steps take
 * minutes, so it gets a fixed slice rather than one sized by bytes.
 */
export const COMFY_PROGRESS_SHARE = 0.3

/** What the Install step's single bar is drawn from. */
export type FirstRunProgressInput = {
  /** ComfyUI's install steps (the job's, or placeholders before it exists). */
  runtimeSteps: readonly DownloadStepView[]
  /** The picked Blueprint's steps (the job's, or a preview before it exists). */
  blueprintSteps: readonly DownloadStepView[]
  /**
   * The chat model's steps (the job's, or a preview before it exists), with Chat mode on;
   * left out when setup installs no chat model.
   */
  chatModelSteps?: readonly DownloadStepView[]
  /** Percent read from the live status line for ComfyUI's running step (extract), if any. */
  runtimeDetailPct: number | null
}

/**
 * One bar for the whole setup: ComfyUI then the models (Blueprint and chat model), never
 * resetting between them.
 */
export type FirstRunProgress = {
  /** 0–100 across ComfyUI and the models. */
  pct: number
  /**
   * A step is running that reports no progress of its own (preparing Python,
   * configure), so the bar should show it's busy rather than look stuck.
   */
  working: boolean
}

const isLive = (step: DownloadStepView) =>
  step.status === "running" || step.status === "paused"

function byteFraction(step: DownloadStepView): number | null {
  if (step.bytesTotal == null || step.bytesTotal <= 0) return null
  return Math.min(1, step.bytesDone / step.bytesTotal)
}

/** How far one step is, 0–1: done counts fully, a live step by its bytes or status line %. */
function stepFraction(
  step: DownloadStepView,
  detailPct: number | null
): number {
  if (step.status === "done") return 1
  const bytes = byteFraction(step)
  if (bytes != null) return bytes
  if (isLive(step) && step.stepKind !== "http" && detailPct != null) {
    return Math.min(100, Math.max(0, detailPct)) / 100
  }
  return 0
}

/**
 * How far a list of steps is, 0–1. Downloads whose sizes are all known count by bytes (a
 * Blueprint's big model outweighs its small files); otherwise each step counts the same.
 */
function partFraction(
  steps: readonly DownloadStepView[],
  detailPct: number | null
): number {
  if (steps.length === 0) return 0
  const sized = steps.every(
    (s) => s.stepKind === "http" && s.bytesTotal != null && s.bytesTotal > 0
  )
  if (sized) {
    let done = 0
    let total = 0
    for (const s of steps) {
      const size = s.bytesTotal ?? 0
      total += size
      done += s.status === "done" ? size : Math.min(size, s.bytesDone)
    }
    return total > 0 ? done / total : 0
  }
  const sum = steps.reduce((acc, s) => acc + stepFraction(s, detailPct), 0)
  return sum / steps.length
}

/**
 * The Install step's single progress bar. ComfyUI fills the first `COMFY_PROGRESS_SHARE`
 * and the models (the Blueprint and the chat model, counted together) the rest, so the bar
 * carries on from where ComfyUI stopped instead of starting again at zero, and only fills
 * once every download has finished.
 */
export function firstRunInstallProgress(
  input: FirstRunProgressInput
): FirstRunProgress {
  const modelSteps = [...input.blueprintSteps, ...(input.chatModelSteps ?? [])]
  const runtime = partFraction(input.runtimeSteps, input.runtimeDetailPct)
  const models = partFraction(modelSteps, null)
  const pct =
    (COMFY_PROGRESS_SHARE * runtime + (1 - COMFY_PROGRESS_SHARE) * models) * 100
  const live = [...input.runtimeSteps, ...modelSteps].find(
    (s) => s.status === "running"
  )
  const working =
    live != null &&
    live.stepKind !== "http" &&
    byteFraction(live) == null &&
    !(input.runtimeSteps.includes(live) && input.runtimeDetailPct != null)
  return { pct: Math.min(100, Math.max(0, pct)), working }
}
