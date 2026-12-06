import { describe, expect, it } from "vitest"
import type { DownloadSnapshot } from "@/lib/host"
import {
  makeBlueprint,
  makeDownloadJob,
  makePromptToolsModels,
  makeRuntimeInstall,
} from "@/test/fixtures"
import {
  currentOrLatestJob,
  latestFinishedJob,
  snapshotHasJob,
} from "./downloads"
import {
  deriveFirstRunInstall,
  type FirstRunInstallInput,
} from "./install-status"

const runtimeJob = (partial: Parameters<typeof makeDownloadJob>[0] = {}) =>
  makeDownloadJob({
    kind: "runtime",
    spec: { kind: "runtime", engine: "comfyui" },
    ...partial,
  })
const krea = (partial: Parameters<typeof makeDownloadJob>[0] = {}) =>
  makeDownloadJob({
    kind: "blueprint",
    spec: { kind: "blueprint", id: "krea2-turbo" },
    ...partial,
  })

function snap(partial: Partial<DownloadSnapshot> = {}): DownloadSnapshot {
  return { active: null, paused: [], queued: [], history: [], ...partial }
}

function input(
  partial: Partial<FirstRunInstallInput> = {}
): FirstRunInstallInput {
  return {
    snapshot: snap(),
    runtimes: [makeRuntimeInstall()],
    blueprints: [
      makeBlueprint({
        id: "krea2-turbo",
        name: "Krea 2 Turbo",
        modelCount: 1,
        modelsReady: 0,
      }),
    ],
    blueprintId: "krea2-turbo",
    ...partial,
  }
}

describe("deriveFirstRunInstall", () => {
  it("uses one Installing title for ComfyUI and the Blueprint, then finishing", () => {
    expect(deriveFirstRunInstall(input({ runtimes: [] })).title).toBe(
      "Installing"
    )
    // Configure marks ComfyUI ready mid-job; the title waits for the job.
    expect(
      deriveFirstRunInstall(
        input({ snapshot: snap({ active: runtimeJob({ status: "running" }) }) })
      ).title
    ).toBe("Installing")
    expect(deriveFirstRunInstall(input()).title).toBe("Installing")
    expect(
      deriveFirstRunInstall(
        input({
          blueprints: [makeBlueprint({ id: "krea2-turbo", modelsReady: 1 })],
        })
      )
    ).toMatchObject({ title: "Finishing setup", blueprintInstalled: true })
  })

  it("reports a failed ComfyUI install from its saved state first", () => {
    const status = deriveFirstRunInstall(
      input({
        runtimes: [
          makeRuntimeInstall({ installState: "failed", error: "boom" }),
        ],
        snapshot: snap({
          history: [runtimeJob({ status: "error", error: "x" })],
        }),
      })
    )
    expect(status).toMatchObject({ runtimeFailed: true, error: "boom" })
  })

  it("reports a failed runtime job from history, but not while one is pending", () => {
    const failed = snap({
      history: [runtimeJob({ status: "error", error: "extract failed" })],
    })
    expect(deriveFirstRunInstall(input({ snapshot: failed }))).toMatchObject({
      runtimeFailed: true,
      error: "extract failed",
    })
    expect(
      deriveFirstRunInstall(
        input({
          snapshot: { ...failed, queued: [runtimeJob({ id: "again" })] },
        })
      )
    ).toMatchObject({
      runtimeFailed: false,
      runtimeJobPending: true,
      error: null,
    })
  })

  it("ignores an older runtime failure when the newest job succeeded", () => {
    const status = deriveFirstRunInstall(
      input({
        snapshot: snap({
          history: [
            runtimeJob({ id: "new", status: "done" }),
            runtimeJob({ id: "old", status: "error", error: "old" }),
          ],
        }),
      })
    )
    expect(status).toMatchObject({ runtimeFailed: false, error: null })
  })

  it("doesn't count a fresh ComfyUI attempt's old saved failure while its job is queued", () => {
    const status = deriveFirstRunInstall(
      input({
        runtimes: [
          makeRuntimeInstall({ installState: "failed", error: "cancelled" }),
        ],
        snapshot: snap({ queued: [runtimeJob({ id: "again" })] }),
      })
    )
    expect(status).toMatchObject({
      runtimeFailed: false,
      runtimeJobPending: true,
      error: null,
    })
  })

  it("reports a failed Blueprint job only once ComfyUI is done", () => {
    const failed = snap({ history: [krea({ status: "error", error: "404" })] })
    expect(deriveFirstRunInstall(input({ snapshot: failed }))).toMatchObject({
      blueprintJobFailed: true,
      error: "404",
    })
    expect(
      deriveFirstRunInstall(input({ snapshot: failed, runtimes: [] }))
    ).toMatchObject({ blueprintJobFailed: false, error: null })

    const activeError = snap({ active: krea({ status: "error", error: null }) })
    expect(
      deriveFirstRunInstall(input({ snapshot: activeError }))
    ).toMatchObject({
      blueprintJobFailed: true,
      blueprintJobPending: false,
      error: "Blueprint install failed",
    })
  })

  it("treats a cancelled Blueprint job as not started, so picking it again starts afresh", () => {
    const cancelled = snap({ history: [krea({ status: "cancelled" })] })
    expect(deriveFirstRunInstall(input({ snapshot: cancelled }))).toMatchObject(
      {
        blueprintJobFailed: false,
        blueprintJobPending: false,
        pendingBlueprintJob: null,
        error: null,
      }
    )
  })

  it("points Pause / Resume at ComfyUI's job while it installs, then the Blueprint's", () => {
    const comfy = runtimeJob({ id: "rt", status: "running" })
    expect(
      deriveFirstRunInstall(input({ snapshot: snap({ active: comfy }) }))
        .setupJob?.id
    ).toBe("rt")
    const pausedComfy = runtimeJob({ id: "rt", status: "paused" })
    expect(
      deriveFirstRunInstall(input({ snapshot: snap({ active: pausedComfy }) }))
        .setupJob?.status
    ).toBe("paused")
    const bp = krea({ id: "bp", status: "running" })
    expect(
      deriveFirstRunInstall(input({ snapshot: snap({ active: bp }) }))
    ).toMatchObject({
      setupJob: { id: "bp" },
      pendingBlueprintJob: { id: "bp" },
    })
    const queuedBp = krea({ id: "bpq", status: "queued" })
    expect(
      deriveFirstRunInstall(input({ snapshot: snap({ queued: [queuedBp] }) }))
        .pendingBlueprintJob?.id
    ).toBe("bpq")
    expect(deriveFirstRunInstall(input()).setupJob).toBeNull()
  })

  it("tracks only the picked Blueprint's jobs", () => {
    const other = makeDownloadJob({
      kind: "blueprint",
      spec: { kind: "blueprint", id: "flux2-dev" },
      status: "error",
    })
    expect(
      deriveFirstRunInstall(input({ snapshot: snap({ active: other }) }))
    ).toMatchObject({
      activeBlueprintJob: null,
      blueprintJobFailed: false,
    })
    expect(
      deriveFirstRunInstall(
        input({ snapshot: snap({ queued: [krea({ id: "q" })] }) })
      ).blueprintJobPending
    ).toBe(true)
  })

  describe("with a chat model", () => {
    const qwen9 = (partial: Parameters<typeof makeDownloadJob>[0] = {}) =>
      makeDownloadJob({
        kind: "prompt-tools",
        spec: { kind: "prompt-tools", provider: "qwen3.5-9b" },
        ...partial,
      })
    const installedBlueprint = makeBlueprint({
      id: "krea2-turbo",
      modelCount: 1,
      modelsReady: 1,
    })
    const chat = (partial: Partial<FirstRunInstallInput> = {}) =>
      input({
        blueprints: [installedBlueprint],
        chatModelId: "qwen3.5-9b",
        promptToolsModels: makePromptToolsModels(),
        ...partial,
      })

    it("reads the chat model as installed from the Prompt Tools model list", () => {
      expect(deriveFirstRunInstall(chat())).toMatchObject({
        chatModelInstalled: false,
        title: "Installing",
      })
      expect(
        deriveFirstRunInstall(
          chat({
            promptToolsModels: makePromptToolsModels({
              installed: ["qwen3.5-9b"],
            }),
          })
        )
      ).toMatchObject({ chatModelInstalled: true, title: "Finishing setup" })
      // The other model being installed doesn't count.
      expect(
        deriveFirstRunInstall(
          chat({
            promptToolsModels: makePromptToolsModels({
              installed: ["qwen3.5-4b"],
            }),
          })
        ).chatModelInstalled
      ).toBe(false)
    })

    it("tracks the picked chat model's job, and points Pause at it after the Blueprint", () => {
      const job = qwen9({ id: "chat", status: "running" })
      expect(
        deriveFirstRunInstall(chat({ snapshot: snap({ active: job }) }))
      ).toMatchObject({
        chatModelJobPending: true,
        pendingChatModelJob: { id: "chat" },
        setupJob: { id: "chat" },
      })
      const other = makeDownloadJob({
        kind: "prompt-tools",
        spec: { kind: "prompt-tools", provider: "qwen3.5-4b" },
        status: "running",
      })
      expect(
        deriveFirstRunInstall(chat({ snapshot: snap({ active: other }) }))
          .chatModelJobPending
      ).toBe(false)
      const bp = krea({ id: "bp", status: "running" })
      expect(
        deriveFirstRunInstall(
          chat({ snapshot: snap({ active: bp, queued: [job] }) })
        ).setupJob?.id
      ).toBe("bp")
    })

    it("reports a failed chat model job once ComfyUI is done", () => {
      const failed = qwen9({ status: "error", error: "Hash mismatch" })
      expect(
        deriveFirstRunInstall(chat({ snapshot: snap({ history: [failed] }) }))
      ).toMatchObject({ chatModelJobFailed: true, error: "Hash mismatch" })
      expect(
        deriveFirstRunInstall(
          chat({ runtimes: [], snapshot: snap({ history: [failed] }) })
        ).chatModelJobFailed
      ).toBe(false)
      // A cancelled one isn't a failure.
      expect(
        deriveFirstRunInstall(
          chat({
            snapshot: snap({ history: [qwen9({ status: "cancelled" })] }),
          })
        ).chatModelJobFailed
      ).toBe(false)
    })

    it("ignores the chat model when there is none to install", () => {
      expect(
        deriveFirstRunInstall(
          input({ blueprints: [installedBlueprint], chatModelId: null })
        )
      ).toMatchObject({ chatModelInstalled: false, title: "Finishing setup" })
    })
  })
})

describe("download snapshot helpers", () => {
  const newest = runtimeJob({ id: "new", status: "done" })
  const older = runtimeJob({ id: "old", status: "error" })
  const isRuntime = (j: { kind: string }) => j.kind === "runtime"

  it("takes history as newest first", () => {
    expect(
      latestFinishedJob(snap({ history: [newest, older] }), isRuntime)
    ).toBe(newest)
  })

  it("prefers the running job, then the queued one, then the newest finished", () => {
    const running = runtimeJob({ id: "run", status: "running" })
    const queued = runtimeJob({ id: "queued" })
    const history = [newest, older]
    expect(
      currentOrLatestJob(
        snap({ active: running, paused: [], queued: [queued], history }),
        isRuntime
      )
    ).toBe(running)
    expect(
      currentOrLatestJob(snap({ queued: [queued], history }), isRuntime)
    ).toBe(queued)
    expect(currentOrLatestJob(snap({ history }), isRuntime)).toBe(newest)
    expect(currentOrLatestJob(snap(), isRuntime)).toBeNull()
  })

  it("finds a job id anywhere in the snapshot", () => {
    expect(snapshotHasJob(snap({ history: [older] }), "old")).toBe(true)
    expect(snapshotHasJob(snap({ active: newest }), "new")).toBe(true)
    expect(snapshotHasJob(snap({ queued: [newest] }), "new")).toBe(true)
    expect(snapshotHasJob(snap(), "new")).toBe(false)
  })
})
