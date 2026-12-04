import { describe, expect, it, vi } from "vitest"
import type { DownloadJobView, DownloadStepView } from "@/lib/host"
import {
  activeStepOf,
  checkingLine,
  checkPct,
  detailPct,
  formatPct,
  friendlyInstallStatus,
  jobPct,
  statusLabel,
  stepStatusIcon,
  transferLine,
  withoutTrailingPct,
} from "./download-progress"

describe("friendlyInstallStatus", () => {
  it("simplifies extension pin / restart messages", () => {
    expect(
      friendlyInstallStatus(
        "ComfyUI-QwenVL ready at c522c43 - restart ComfyUI if it was already running"
      )
    ).toBe("ComfyUI-QwenVL ready")
    expect(
      friendlyInstallStatus(
        "Prompt Tools ready — restart ComfyUI if it was already running"
      )
    ).toBe("Prompt Tools ready")
    expect(
      friendlyInstallStatus(
        "Updating ComfyUI-QwenVL to pin c522c43 (required by this app version)…"
      )
    ).toBe("Installing extensions…")
    expect(
      friendlyInstallStatus("Installing ComfyUI-QwenVL Python dependencies…")
    ).toBe("Installing Python dependencies…")
    expect(friendlyInstallStatus("Installing Python packages…")).toBe(
      "Installing Python packages…"
    )
    expect(friendlyInstallStatus("Bootstrapping pip…")).toBe(
      "Preparing Python…"
    )
    expect(friendlyInstallStatus("Preparing pip…")).toBe("Preparing Python…")
    expect(friendlyInstallStatus("Python ready")).toBe("Python ready")
    expect(friendlyInstallStatus("Python packages ready")).toBe(
      "Python packages ready"
    )
    expect(friendlyInstallStatus("custom node ready")).toBe("Extensions ready")
    expect(friendlyInstallStatus("Installing Visual C++ runtime…")).toBe(
      "Installing system runtime…"
    )
    expect(friendlyInstallStatus("Could not place VCRUNTIME140.dll")).toBe(
      "Installing system runtime…"
    )
  })

  it("leaves plain messages alone", () => {
    expect(friendlyInstallStatus("Installing extensions…")).toBe(
      "Installing extensions…"
    )
    expect(friendlyInstallStatus("Extracting ComfyUI…")).toBe(
      "Extracting ComfyUI…"
    )
  })
})

function step(partial: Partial<DownloadStepView> = {}): DownloadStepView {
  return {
    id: "s1",
    idx: 0,
    stepKind: "http",
    label: "Download",
    status: "running",
    bytesDone: 0,
    bytesTotal: null,
    error: null,
    checking: null,
    ...partial,
  }
}

function job(partial: Partial<DownloadJobView>): DownloadJobView {
  return {
    id: "j1",
    spec: { kind: "blueprint", id: "k1" },
    title: "Model",
    kind: "blueprint",
    status: "running",
    error: null,
    createdAt: 0,
    updatedAt: 0,
    steps: [],
    activeLabel: null,
    downloaded: 0,
    total: null,
    providers: [],
    ...partial,
  }
}

describe("statusLabel", () => {
  it("maps known statuses and falls back to Waiting", () => {
    expect(statusLabel("done")).toBe("Ready")
    expect(statusLabel("error")).toBe("Failed")
    expect(statusLabel("cancelled")).toBe("Cancelled")
    expect(statusLabel("paused")).toBe("Paused")
    expect(statusLabel("running")).toBe("Running")
    expect(statusLabel("queued")).toBe("Waiting")
  })
})

describe("jobPct", () => {
  it("uses job totals for http transfer steps", () => {
    expect(
      jobPct(
        job({
          downloaded: 50,
          total: 200,
          steps: [step({ status: "running", stepKind: "http" })],
        })
      )
    ).toBe(25)
  })

  it("returns null for non-http active steps", () => {
    expect(
      jobPct(
        job({
          downloaded: 100,
          total: 100,
          steps: [step({ status: "running", stepKind: "action" })],
        })
      )
    ).toBeNull()
  })

  it("falls back to active step bytes when job total is missing", () => {
    expect(
      jobPct(
        job({
          steps: [
            step({
              status: "paused",
              stepKind: "http",
              bytesDone: 40,
              bytesTotal: 80,
            }),
          ],
        })
      )
    ).toBe(50)
  })

  it("returns null when no usable totals", () => {
    expect(
      jobPct(
        job({
          total: null,
          steps: [step({ status: "running", bytesTotal: null })],
        })
      )
    ).toBeNull()
    expect(jobPct(job({ total: 0, steps: [] }))).toBeNull()
  })

  it("clamps over 100", () => {
    expect(jobPct(job({ downloaded: 200, total: 100, steps: [step()] }))).toBe(
      100
    )
  })
})

describe("detailPct", () => {
  it("parses and clamps percent from status detail", () => {
    expect(detailPct(null)).toBeNull()
    expect(detailPct(undefined)).toBeNull()
    expect(detailPct("Extracting…")).toBeNull()
    expect(detailPct("Extracting… 20%")).toBe(20)
    expect(detailPct("almost 150%")).toBe(100)
    expect(detailPct("0%")).toBe(0)
  })

  it("returns null when parsed percent is not finite", () => {
    const finite = vi.spyOn(Number, "isFinite").mockReturnValueOnce(false)
    expect(detailPct("12%")).toBeNull()
    finite.mockRestore()
  })
})

describe("formatPct", () => {
  it("formats whole numbers, rounding down, and clamps", () => {
    expect(formatPct(12.345)).toBe("12%")
    expect(formatPct(99.9)).toBe("99%")
    expect(formatPct(150)).toBe("100%")
    expect(formatPct(-3)).toBe("0%")
  })
})

describe("stepStatusIcon", () => {
  it("maps every status branch", () => {
    expect(stepStatusIcon("done")).toBe("✓")
    expect(stepStatusIcon("error")).toBe("!")
    expect(stepStatusIcon("running")).toBe("●")
    expect(stepStatusIcon("paused")).toBe("●")
    expect(stepStatusIcon("queued")).toBe("○")
    expect(stepStatusIcon("cancelled")).toBe("○")
  })
})

describe("activeStepOf", () => {
  it("finds the running or paused step", () => {
    const paused = step({ id: "b", status: "paused" })
    expect(
      activeStepOf(job({ steps: [step({ status: "done" }), paused] }))
    ).toBe(paused)
    expect(activeStepOf(job({ steps: [step({ status: "queued" })] }))).toBe(
      undefined
    )
    expect(activeStepOf(null)).toBe(undefined)
  })
})

describe("withoutTrailingPct", () => {
  it("drops a trailing percent from a status line", () => {
    expect(withoutTrailingPct("Extracting… 20%")).toBe("Extracting…")
    expect(withoutTrailingPct("Extracting 12.5 %")).toBe("Extracting")
    expect(withoutTrailingPct("Configuring")).toBe("Configuring")
    expect(withoutTrailingPct(null)).toBe("")
  })
})

describe("transferLine", () => {
  const MB = 1024 ** 2

  it("is null while the active step is not a download", () => {
    expect(
      transferLine(job({ steps: [step({ stepKind: "action" })] }), 10 * MB)
    ).toBeNull()
    expect(transferLine(job({ steps: [] }), 10 * MB)).toBeNull()
    expect(transferLine(null, 0)).toBeNull()
  })

  it("shows bytes, speed and ETA while bytes move", () => {
    const running = job({
      downloaded: 10 * MB,
      total: 40 * MB,
      steps: [step()],
    })
    expect(transferLine(running, 10 * MB)).toBe(
      "10.0 MB / 40.0 MB · 10.0 MB/s · ETA ~5s"
    )
    // Too slow to trust an ETA.
    expect(transferLine(running, 1)).toBe("10.0 MB / 40.0 MB")
    expect(transferLine(running, 10 * MB, { stalled: true })).toBe(
      "10.0 MB / 40.0 MB · stalled, waiting for data…"
    )
    expect(
      transferLine({ ...running, status: "paused" }, 10 * MB, {
        stalled: true,
      })
    ).toBe("10.0 MB / 40.0 MB")
  })

  it("falls back to the step's bytes, then to Preparing…", () => {
    expect(
      transferLine(
        job({ steps: [step({ bytesDone: 2048, bytesTotal: 4096 })] }),
        0
      )
    ).toBe("2.0 KB / 4.0 KB")
    expect(transferLine(job({ steps: [step({ bytesDone: 2048 })] }), 0)).toBe(
      "2.0 KB"
    )
    expect(transferLine(job({ steps: [step()] }), 0)).toBe("Preparing…")
  })

  it("says the file is being checked once every byte is in", () => {
    const checking = job({
      downloaded: 40 * MB,
      total: 40 * MB,
      steps: [
        step({
          bytesDone: 40 * MB,
          bytesTotal: 40 * MB,
          checking: {
            file: "model.safetensors",
            checked: 10 * MB,
            size: 40 * MB,
          },
        }),
      ],
    })
    // No speed, ETA or "stalled": nothing is arriving, the file is being read back.
    expect(transferLine(checking, 10 * MB, { stalled: true })).toBe(
      "Checking model.safetensors… 25%"
    )
  })
})

describe("checkPct / checkingLine", () => {
  it("is the share of the file read so far, rounded down", () => {
    const checking = step({
      checking: { file: "a.7z", checked: 999, size: 1000 },
    })
    expect(checkPct(checking)).toBeCloseTo(99.9)
    expect(checkingLine(checking)).toBe("Checking a.7z… 99%")
    expect(
      checkingLine(step({ checking: { file: "empty", checked: 0, size: 0 } }))
    ).toBe("Checking empty… 0%")
  })

  it("is null when no check runs", () => {
    expect(checkPct(step())).toBeNull()
    expect(checkingLine(step())).toBeNull()
    expect(checkingLine(undefined)).toBeNull()
  })
})
