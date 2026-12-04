import { describe, expect, it } from "vitest"
import { render, screen } from "@testing-library/react"
import type { JobQueueItem } from "@/lib/host"
import {
  BLOCKED_BY_PAUSED,
  KindGlyph,
  kindLabel,
  queueBlockedByPause,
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
  ...partial,
})

describe("queue-labels", () => {
  it("kindLabel covers known and unknown kinds", () => {
    expect(kindLabel("generate")).toBe("Generate")
    expect(kindLabel("prompt-tool")).toBe("Prompt Tools")
    expect(kindLabel("other")).toBe("other")
  })

  it("statusLabel covers running/paused/waiting", () => {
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

  it("statusTone covers completed/failed/cancelled/default", () => {
    expect(statusTone("completed")).toContain("emerald")
    expect(statusTone("failed")).toContain("destructive")
    expect(statusTone("cancelled")).toContain("destructive")
    expect(statusTone("queued")).toContain("muted")
  })

  it("KindGlyph picks icons by kind", () => {
    const { container, rerender } = render(<KindGlyph kind="generate" />)
    expect(container.querySelector("svg")).toBeTruthy()
    rerender(<KindGlyph kind="prompt-tool" />)
    expect(container.querySelector("svg")).toBeTruthy()
    expect(screen.queryByRole("img")).toBeNull()
  })
})
