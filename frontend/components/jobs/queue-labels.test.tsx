import { describe, expect, it } from "vitest"
import { render, screen } from "@testing-library/react"
import type { JobQueueItem } from "@/lib/host"
import {
  BLOCKED_BY_PAUSED,
  KindGlyph,
  jobActionLabel,
  jobName,
  kindLabel,
  queueBlockedByPause,
  queueDragAccessibility,
  queueLabel,
  statusLabel,
  statusTone,
} from "./queue-labels"

const item = (partial: Partial<JobQueueItem>): JobQueueItem => ({
  jobId: "j1",
  kind: "generate",
  label: "Gen",
  status: "queued",
  stopping: null,
  prompt: null,
  meta: null,
  batch: null,
  ...partial,
})

describe("queue-labels", () => {
  it("kindLabel names each job kind, and shows an unknown kind as it is", () => {
    expect(kindLabel("generate")).toBe("Generate")
    expect(kindLabel("prompt-tools")).toBe("Prompt Tools")
    expect(kindLabel("upscale")).toBe("Upscale")
    expect(kindLabel("select-mask")).toBe("Select by name")
    expect(kindLabel("remove-background")).toBe("Remove background")
    expect(kindLabel("chat")).toBe("Chat")
    expect(kindLabel("other")).toBe("other")
  })

  it("statusLabel shows the step while running, else Running, Paused or Waiting", () => {
    expect(statusLabel(item({ status: "running" }), "1/10")).toBe("1/10")
    expect(statusLabel(item({ status: "running" }), null)).toBe("Running")
    expect(statusLabel(item({ status: "paused" }), null)).toBe("Paused")
    expect(statusLabel(item({ status: "queued" }), null)).toBe("Waiting")
  })

  it("statusLabel shows a running job that is still stopping", () => {
    expect(
      statusLabel(item({ status: "running", stopping: "pause" }), "3/10")
    ).toBe("Pausing…")
    expect(
      statusLabel(item({ status: "running", stopping: "cancel" }), "3/10")
    ).toBe("Cancelling…")
  })

  it("statusLabel says a waiting job is blocked by a paused job", () => {
    const waiting = item({ status: "queued" })
    expect(statusLabel(waiting, null, { blocked: true })).toBe("Blocked")
    expect(statusLabel(waiting, null, { blocked: true, long: true })).toBe(
      BLOCKED_BY_PAUSED
    )
    expect(BLOCKED_BY_PAUSED).toBe("Blocked by paused job")
    // Only waiting jobs are blocked; the paused job itself stays Paused.
    expect(
      statusLabel(item({ status: "paused" }), null, { blocked: true })
    ).toBe("Paused")
  })

  it("queueBlockedByPause is true only while a paused job holds the GPU", () => {
    expect(queueBlockedByPause([])).toBe(false)
    expect(
      queueBlockedByPause([item({ status: "running" }), item({ jobId: "j2" })])
    ).toBe(false)
    expect(
      queueBlockedByPause([item({ status: "paused" }), item({ jobId: "j2" })])
    ).toBe(true)
  })

  it("statusTone is green when done, red when failed or cancelled, muted otherwise", () => {
    expect(statusTone("completed")).toContain("success")
    expect(statusTone("failed")).toContain("destructive")
    expect(statusTone("cancelled")).toContain("destructive")
    expect(statusTone("queued")).toContain("muted")
  })

  it("KindGlyph picks icons by kind", () => {
    const { container, rerender } = render(<KindGlyph kind="generate" />)
    expect(container.querySelector("svg")).toBeTruthy()
    rerender(<KindGlyph kind="prompt-tools" />)
    expect(container.querySelector("svg")).toBeTruthy()
    rerender(<KindGlyph kind="upscale" />)
    expect(container.querySelector("svg.lucide-scaling")).toBeTruthy()
    rerender(<KindGlyph kind="chat" />)
    expect(container.querySelector("svg.lucide-message-square")).toBeTruthy()
    expect(screen.queryByRole("img")).toBeNull()
  })
})

describe("screen-reader names for queued jobs", () => {
  it("names a job by its label and prompt, never its id", () => {
    expect(jobName(item({ label: "Portrait" }))).toBe("Portrait")
    expect(jobName(item({ label: "Portrait", prompt: "a red fox" }))).toBe(
      "Portrait: a red fox"
    )
    expect(
      jobActionLabel("Cancel job", item({ label: "Portrait", prompt: "fox" }))
    ).toBe("Cancel job, Portrait: fox")
  })

  it("names a job Chat queued Chat, whatever the host labelled it", () => {
    const chat = { threadId: "t1", messageId: "m1" }
    expect(queueLabel(item({ label: "Portrait" }))).toBe("Portrait")
    expect(queueLabel(item({ label: "Portrait", chat }))).toBe("Chat")
    expect(queueLabel(item({ kind: "upscale", label: "Upscale", chat }))).toBe(
      "Chat"
    )
    expect(queueLabel(item({ kind: "chat", label: "Chat" }))).toBe("Chat")
    expect(
      jobActionLabel(
        "Cancel job",
        item({ label: "Portrait", prompt: "fox", chat })
      )
    ).toBe("Cancel job, Chat: fox")
  })

  it("reads drag-to-reorder steps with job names and places", () => {
    const waiting = [
      item({ jobId: "0b6c2f9e-uuid-a", label: "Fox", prompt: "a red fox" }),
      item({ jobId: "0b6c2f9e-uuid-b", label: "Owl" }),
      item({ jobId: "0b6c2f9e-uuid-c", label: "Cat" }),
    ]
    const { announcements, screenReaderInstructions } =
      queueDragAccessibility(waiting)
    const active = { id: "0b6c2f9e-uuid-c" } as never
    const over = { id: "0b6c2f9e-uuid-a" } as never

    expect(announcements.onDragStart({ active })).toBe(
      "Picked up Cat, place 3 of 3 in the queue."
    )
    expect(announcements.onDragOver({ active, over })).toBe(
      "Cat moved to place 1 of 3."
    )
    expect(announcements.onDragOver({ active, over: null })).toBe(
      "Cat is outside the queue."
    )
    expect(announcements.onDragEnd({ active, over })).toBe(
      "Cat dropped at place 1 of 3."
    )
    expect(announcements.onDragEnd({ active, over: null })).toBe(
      "Cat dropped. The order didn't change."
    )
    expect(announcements.onDragCancel({ active, over })).toBe(
      "Move cancelled. Cat stays at place 3 of 3."
    )
    const all = [
      announcements.onDragStart({ active }),
      announcements.onDragOver({ active, over }),
      announcements.onDragEnd({ active, over }),
      announcements.onDragCancel({ active, over }),
      screenReaderInstructions.draggable,
    ].join(" ")
    expect(all).not.toMatch(/uuid/)
  })
})
