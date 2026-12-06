import { describe, expect, it } from "vitest"
import type { DownloadStepView } from "@/lib/host"
import { COMFY_PROGRESS_SHARE, firstRunInstallProgress } from "./progress"

function step(partial: Partial<DownloadStepView> = {}): DownloadStepView {
  return {
    id: partial.id ?? `s-${Math.random()}`,
    idx: 0,
    stepKind: "action",
    label: "Step",
    status: "queued",
    bytesDone: 0,
    bytesTotal: null,
    error: null,
    checking: null,
    ...partial,
  }
}

/** ComfyUI's five steps with the first `done` finished and the next one in `live`. */
function comfy(
  done: number,
  live: Partial<DownloadStepView> | null = null
): DownloadStepView[] {
  return Array.from({ length: 5 }, (_, idx) => {
    if (idx < done) return step({ idx, status: "done" })
    if (idx === done && live) return step({ idx, status: "running", ...live })
    return step({ idx })
  })
}

const model = (partial: Partial<DownloadStepView> = {}) =>
  step({ stepKind: "http", ...partial })

describe("firstRunInstallProgress", () => {
  it("starts at zero with nothing done", () => {
    expect(
      firstRunInstallProgress({
        runtimeSteps: comfy(0),
        blueprintSteps: [model()],
        runtimeDetailPct: null,
      })
    ).toEqual({ pct: 0, working: false })
  })

  it("carries on from ComfyUI into the Blueprint instead of resetting", () => {
    const comfyDone = firstRunInstallProgress({
      runtimeSteps: comfy(5),
      blueprintSteps: [model({ bytesTotal: 100 })],
      runtimeDetailPct: null,
    })
    expect(comfyDone.pct).toBeCloseTo(COMFY_PROGRESS_SHARE * 100)
    const blueprintStarted = firstRunInstallProgress({
      runtimeSteps: comfy(5),
      blueprintSteps: [
        model({ status: "running", bytesDone: 10, bytesTotal: 100 }),
      ],
      runtimeDetailPct: null,
    })
    expect(blueprintStarted.pct).toBeGreaterThan(comfyDone.pct)
    expect(
      firstRunInstallProgress({
        runtimeSteps: comfy(5),
        blueprintSteps: [model({ status: "done", bytesTotal: 100 })],
        runtimeDetailPct: null,
      }).pct
    ).toBe(100)
  })

  it("only fills once the Blueprint and the chat model have both finished", () => {
    const blueprintDone = firstRunInstallProgress({
      runtimeSteps: comfy(5),
      blueprintSteps: [model({ status: "done", bytesTotal: 100 })],
      chatModelSteps: [model({ bytesTotal: 100 })],
      runtimeDetailPct: null,
    })
    expect(blueprintDone.pct).toBeCloseTo(
      (COMFY_PROGRESS_SHARE + (1 - COMFY_PROGRESS_SHARE) * 0.5) * 100
    )
    expect(
      firstRunInstallProgress({
        runtimeSteps: comfy(5),
        blueprintSteps: [model({ status: "done", bytesTotal: 100 })],
        chatModelSteps: [model({ status: "done", bytesTotal: 100 })],
        runtimeDetailPct: null,
      }).pct
    ).toBe(100)
  })

  it("weighs Blueprint files by size once every size is known", () => {
    const progress = firstRunInstallProgress({
      runtimeSteps: comfy(5),
      blueprintSteps: [
        model({ status: "done", bytesDone: 10, bytesTotal: 10 }),
        model({ status: "running", bytesDone: 45, bytesTotal: 90 }),
      ],
      runtimeDetailPct: null,
    })
    // 55 of 100 bytes.
    expect(progress.pct).toBeCloseTo(
      (COMFY_PROGRESS_SHARE + (1 - COMFY_PROGRESS_SHARE) * 0.55) * 100
    )
  })

  it("counts each ComfyUI step, with the download by its bytes", () => {
    const progress = firstRunInstallProgress({
      runtimeSteps: comfy(0, {
        stepKind: "http",
        bytesDone: 50,
        bytesTotal: 100,
      }),
      blueprintSteps: [],
      runtimeDetailPct: null,
    })
    expect(progress.pct).toBeCloseTo(COMFY_PROGRESS_SHARE * 100 * (0.5 / 5))
    expect(progress.working).toBe(false)
  })

  it("uses the status line % for extract", () => {
    const progress = firstRunInstallProgress({
      runtimeSteps: comfy(1, { label: "Extract" }),
      blueprintSteps: [],
      runtimeDetailPct: 40,
    })
    expect(progress.pct).toBeCloseTo(COMFY_PROGRESS_SHARE * 100 * (1.4 / 5))
    expect(progress.working).toBe(false)
  })

  it("shows it's busy during a Python step that reports no %", () => {
    const python = firstRunInstallProgress({
      runtimeSteps: comfy(3, { label: "Prepare Python" }),
      blueprintSteps: [],
      runtimeDetailPct: null,
    })
    expect(python.working).toBe(true)
    // Three of five ComfyUI steps done: the bar isn't empty either.
    expect(python.pct).toBeCloseTo(COMFY_PROGRESS_SHARE * 100 * (3 / 5))
    // A paused step isn't busy.
    expect(
      firstRunInstallProgress({
        runtimeSteps: comfy(3, { status: "paused" }),
        blueprintSteps: [],
        runtimeDetailPct: null,
      }).working
    ).toBe(false)
  })
})
