import { beforeEach, describe, expect, it, vi } from "vitest"
import type {
  ChatMessageUpdated,
  ChatThreadUpdated,
  JobKind,
  JobProgress,
  JobStage,
  JobUpdated,
} from "@/lib/host"

const cbs = vi.hoisted(() => ({
  progress: null as ((p: JobProgress) => void) | null,
  updated: null as ((job: JobUpdated) => void) | null,
  thread: null as ((update: ChatThreadUpdated) => void) | null,
  message: null as ((update: ChatMessageUpdated) => void) | null,
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    onJobProgress: vi.fn(async (fn: (p: JobProgress) => void) => {
      cbs.progress = fn
      return () => {}
    }),
    onJobsUpdated: vi.fn(async (fn: (job: JobUpdated) => void) => {
      cbs.updated = fn
      return () => {}
    }),
    onChatThreadUpdated: vi.fn(
      async (fn: (update: ChatThreadUpdated) => void) => {
        cbs.thread = fn
        return () => {}
      }
    ),
    onChatMessageUpdated: vi.fn(
      async (fn: (update: ChatMessageUpdated) => void) => {
        cbs.message = fn
        return () => {}
      }
    ),
  })
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

import { notifyHostError } from "@/lib/host-error"
import { notify, notifyDismiss, notifyInfo, notifyProgress } from "@/lib/notify"
import { createListenerScope } from "@/lib/host/listener-scope"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeChatMessage, makeJob } from "@/test/fixtures"
import { selectGenerateLane } from "@/components/studio/selectors/select-lane"
import { registerChatListeners } from "./host-listeners-chat"
import { registerJobListeners } from "./host-listeners-jobs"

const KINDS: JobKind[] = [
  "generate",
  "upscale",
  "remove-background",
  "select-mask",
  "prompt-tools",
  "chat",
]
const CHAT = { threadId: "t1", messageId: "m1" }
const STAGES: JobStage[] = [
  "start",
  "run",
  "step",
  "preview",
  "done",
  "error",
  "cancelled",
]

/** Every routing case: each kind, with and without a chat marker. */
const CASES = KINDS.flatMap((kind) =>
  [false, true].map((marked) => ({
    kind,
    marked,
    // The chat model's own turn is Chat's whether or not it carries a marker.
    toChat: marked || kind === "chat",
  }))
)

/** A store whose Image and chat event handlers are spies, with the listeners bound to it. */
async function boundStore() {
  const store = createTestStudioStore()
  const spies = {
    handleChatJobProgress: vi.fn(),
    handleChatJobUpdate: vi.fn(),
    handleToolJobProgress: vi.fn(),
    handleSelectMaskProgress: vi.fn(),
    setGenStatus: vi.fn(),
    setGenStep: vi.fn(),
    dropGenProgress: vi.fn(),
    queueLivePreview: vi.fn(),
    clearLivePreview: vi.fn(),
  }
  store.setState(spies)
  registerJobListeners(createListenerScope(), () => store.getState())
  await vi.waitFor(() => {
    expect(cbs.progress).toBeTruthy()
    expect(cbs.updated).toBeTruthy()
  })
  return { store, spies }
}

function progress(
  kind: JobKind,
  marked: boolean,
  stage: JobStage
): JobProgress {
  return {
    jobId: "j1",
    kind,
    stage,
    message: "m",
    step: 1,
    max: 2,
    previewPath: "C:/tmp/preview.png",
    maskPath: kind === "select-mask" ? "C:/prompt-tools/upload_mask.png" : null,
    chat: marked ? CHAT : null,
  }
}

function update(
  kind: JobKind,
  marked: boolean,
  status: JobUpdated["status"]
): JobUpdated {
  return {
    ...makeJob({
      id: "j1",
      kind,
      status,
      error: status === "failed" ? "boom" : null,
    }),
    chat: marked ? CHAT : null,
  }
}

/** Every way an Image screen reacts to a job event. */
function imageCalls(spies: Awaited<ReturnType<typeof boundStore>>["spies"]) {
  return [
    spies.handleToolJobProgress,
    spies.handleSelectMaskProgress,
    spies.setGenStatus,
    spies.setGenStep,
    spies.dropGenProgress,
    spies.queueLivePreview,
    spies.clearLivePreview,
    vi.mocked(notify),
    vi.mocked(notifyHostError),
    vi.mocked(notifyInfo),
    vi.mocked(notifyProgress),
    vi.mocked(notifyDismiss),
  ].reduce((n, spy) => n + spy.mock.calls.length, 0)
}

beforeEach(() => {
  vi.clearAllMocks()
  cbs.progress = null
  cbs.updated = null
  cbs.thread = null
  cbs.message = null
})

describe("chat://thread-updated", () => {
  it("hands each update to the chat slice", async () => {
    const store = createTestStudioStore()
    const handleChatThreadUpdated = vi.fn()
    store.setState({ handleChatThreadUpdated })
    registerChatListeners(createListenerScope(), () => store.getState())
    await vi.waitFor(() => expect(cbs.thread).toBeTruthy())

    cbs.thread!({ threadId: "t1", deleted: false })
    cbs.thread!({ threadId: "t2", deleted: true })
    expect(handleChatThreadUpdated.mock.calls).toEqual([
      [{ threadId: "t1", deleted: false }],
      [{ threadId: "t2", deleted: true }],
    ])
  })
})

describe("chat://message-updated", () => {
  it("hands each update to the chat slice", async () => {
    const store = createTestStudioStore()
    const handleChatMessageUpdated = vi.fn()
    store.setState({ handleChatMessageUpdated })
    registerChatListeners(createListenerScope(), () => store.getState())
    await vi.waitFor(() => expect(cbs.message).toBeTruthy())

    const update = { threadId: "t1", message: makeChatMessage() }
    cbs.message!(update)
    expect(handleChatMessageUpdated.mock.calls).toEqual([[update]])
  })
})

describe("chat job events reach the chat slice", () => {
  it("keeps a running chat job's latest progress, and drops it once it ends", async () => {
    const store = createTestStudioStore()
    registerJobListeners(createListenerScope(), () => store.getState())
    await vi.waitFor(() => expect(cbs.progress).toBeTruthy())

    cbs.progress!(progress("generate", true, "step"))
    expect(store.getState().chatJobs.j1).toMatchObject({
      chat: CHAT,
      stage: "step",
      step: 1,
      max: 2,
    })
    cbs.updated!(update("generate", true, "completed"))
    expect(store.getState().chatJobs).toEqual({})
  })
})

describe("job event routing between Image and Chat", () => {
  it.each(CASES)(
    "jobs://progress for $kind (marked: $marked) reaches only its own side",
    async ({ kind, marked, toChat }) => {
      const { spies } = await boundStore()
      for (const stage of STAGES) cbs.progress!(progress(kind, marked, stage))

      if (toChat) {
        expect(spies.handleChatJobProgress).toHaveBeenCalledTimes(STAGES.length)
        expect(imageCalls(spies)).toBe(0)
      } else {
        expect(spies.handleChatJobProgress).not.toHaveBeenCalled()
        expect(imageCalls(spies)).toBeGreaterThan(0)
      }
    }
  )

  it.each(CASES)(
    "jobs://updated for $kind (marked: $marked) reaches only its own side",
    async ({ kind, marked, toChat }) => {
      const { spies } = await boundStore()
      const statuses = ["running", "completed", "failed", "cancelled"] as const
      for (const status of statuses) cbs.updated!(update(kind, marked, status))

      if (toChat) {
        expect(spies.handleChatJobUpdate).toHaveBeenCalledTimes(statuses.length)
        expect(imageCalls(spies)).toBe(0)
      } else {
        expect(spies.handleChatJobUpdate).not.toHaveBeenCalled()
      }
    }
  )

  it("sends an unmarked event to the screen its kind belongs to", async () => {
    const { spies } = await boundStore()
    cbs.progress!(progress("prompt-tools", false, "run"))
    expect(spies.handleToolJobProgress).toHaveBeenCalledTimes(1)
    cbs.progress!(progress("select-mask", false, "done"))
    expect(spies.handleSelectMaskProgress).toHaveBeenCalledTimes(1)
    for (const kind of ["generate", "upscale", "remove-background"] as const) {
      cbs.progress!(progress(kind, false, "step"))
    }
    expect(spies.setGenStep).toHaveBeenCalledTimes(3)
    cbs.updated!(update("generate", false, "failed"))
    expect(notifyHostError).toHaveBeenCalledWith(
      "boom",
      "Generation failed",
      expect.anything()
    )
  })

  it("takes a finished chat job off the Job rail, and leaves the stage lane alone", async () => {
    const { store } = await boundStore()
    const chatStep = {
      jobId: "c1",
      kind: "generate" as const,
      label: "Img",
      status: "running" as const,
      stopping: null,
      prompt: "a fox",
      meta: null,
      batch: null,
      chat: CHAT,
    }
    const waiting = {
      ...chatStep,
      jobId: "g1",
      status: "queued" as const,
      chat: null,
    }
    store.setState({ jobQueue: [chatStep, waiting] })
    // The chat step holds the GPU, so Image's generate only waits behind it.
    expect(selectGenerateLane(store.getState()).state).toBe("queued")

    cbs.updated!({ ...update("generate", true, "running"), id: "c1" })
    expect(store.getState().jobQueue).toHaveLength(2)

    cbs.updated!({ ...update("generate", true, "completed"), id: "c1" })
    expect(store.getState().jobQueue.map((i) => i.jobId)).toEqual(["g1"])
    expect(selectGenerateLane(store.getState()).state).toBe("queued")
  })
})
