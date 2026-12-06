import { describe, expect, it } from "vitest"
import type { ChatJobLive } from "@/components/studio/slices/chat"
import type { JobQueueItem } from "@/lib/host"
import {
  chatStatusPhase,
  chatStatusText,
  STARTING_LINE,
  type ChatStatusPhase,
} from "./status-phase"

const CHAT = { threadId: "t1", messageId: "m1" }

function live(partial: Partial<ChatJobLive> = {}): ChatJobLive {
  return {
    jobId: "j1",
    kind: "chat",
    chat: CHAT,
    status: "running",
    stage: "start",
    message: "Loading models…",
    step: null,
    max: null,
    previewPath: null,
    previewRev: 0,
    ...partial,
  }
}

function queued(partial: Partial<JobQueueItem> = {}): JobQueueItem {
  return {
    jobId: "j1",
    kind: "chat",
    label: "Chat",
    status: "queued",
    stopping: null,
    prompt: null,
    meta: null,
    batch: null,
    chat: CHAT,
    ...partial,
  }
}

const phaseText = (phase: ChatStatusPhase) => chatStatusText(phase)

describe("chatStatusPhase", () => {
  it("counts the jobs ahead of the turn's waiting job", () => {
    const queue = [
      queued({ jobId: "img", kind: "generate", status: "running", chat: null }),
      queued({ jobId: "other", kind: "generate", chat: null }),
      queued(),
    ]
    const phase = chatStatusPhase("m1", {}, queue)
    expect(phase).toEqual({ kind: "waiting", ahead: 2 })
    expect(phaseText(phase)).toBe("Waiting for 2 jobs ahead…")
    expect(phaseText({ kind: "waiting", ahead: 1 })).toBe(
      "Waiting for 1 job ahead…"
    )
  })

  it("says the host's own line while the chat model gets going", () => {
    expect(phaseText(chatStatusPhase("m1", { j1: live() }, []))).toBe(
      "Loading models…"
    )
    const reading = live({ stage: "run", message: "Reading the conversation…" })
    expect(phaseText(chatStatusPhase("m1", { j1: reading }, []))).toBe(
      "Reading the conversation…"
    )
  })

  it("shows the tokens while the model thinks", () => {
    const thinking = live({ stage: "step", message: "Thinking…", step: 42 })
    const phase = chatStatusPhase("m1", { j1: thinking }, [])
    expect(phase).toEqual({ kind: "thinking", tokens: 42 })
    expect(phaseText(phase)).toBe("Thinking… 42 tokens")
    expect(phaseText({ kind: "thinking", tokens: null })).toBe("Thinking…")
  })

  it("shows steps and the preview while a picture is made", () => {
    const making = live({
      kind: "generate",
      stage: "preview",
      message: "Running",
      step: 3,
      max: 8,
      previewPath: "C:/tmp/p.png",
      previewRev: 2,
    })
    const phase = chatStatusPhase("m1", { j1: making }, [])
    expect(phase).toEqual({
      kind: "making",
      step: 3,
      max: 8,
      previewPath: "C:/tmp/p.png",
      previewRev: 2,
    })
    expect(phaseText(phase)).toBe("Making… step 3 of 8")
    // Loading its models first reads as the host says.
    const loading = live({ kind: "generate", stage: "start" })
    expect(phaseText(chatStatusPhase("m1", { j1: loading }, []))).toBe(
      "Loading models…"
    )
  })

  it("says when the turn's job is paused", () => {
    const paused = live({ status: "paused", stage: "paused" })
    expect(chatStatusPhase("m1", { j1: paused }, [])).toEqual({
      kind: "paused",
    })
    expect(chatStatusPhase("m1", {}, [queued({ status: "paused" })])).toEqual({
      kind: "paused",
    })
  })

  it("ignores other messages' jobs", () => {
    const other = live({ chat: { threadId: "t1", messageId: "m2" } })
    expect(chatStatusPhase("m1", { j1: other }, [])).toEqual({
      kind: "line",
      text: STARTING_LINE,
    })
  })

  it("reads a running job that hasn't reported yet from the queue", () => {
    expect(chatStatusPhase("m1", {}, [queued({ status: "running" })])).toEqual({
      kind: "line",
      text: STARTING_LINE,
    })
    expect(
      phaseText(
        chatStatusPhase("m1", {}, [
          queued({ kind: "upscale", status: "running" }),
        ])
      )
    ).toBe("Making…")
    // First in line with nothing ahead: about to start.
    expect(chatStatusPhase("m1", {}, [queued()])).toEqual({
      kind: "line",
      text: STARTING_LINE,
    })
  })
})
