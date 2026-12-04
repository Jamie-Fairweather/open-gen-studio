import { beforeEach, describe, expect, it, vi } from "vitest"

const toastManager = vi.hoisted(() => ({
  add: vi.fn(),
  update: vi.fn(),
  close: vi.fn(),
}))

vi.mock("@/components/ui/toast", () => ({ toastManager }))

import {
  notify,
  notifyDismiss,
  notifyError,
  notifyInfo,
  notifyProgress,
  notifySuccess,
  notifyUpdate,
  RUNTIME_TOAST_ID,
} from "./notify"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("notify", () => {
  it("adds toasts and dismisses by id", () => {
    notify({ title: "Hi", description: "d", type: "warning", id: "n1" })
    expect(toastManager.add).toHaveBeenCalledWith({
      id: "n1",
      title: "Hi",
      description: "d",
      type: "warning",
    })

    notifyError("boom")
    expect(toastManager.add).toHaveBeenCalledWith({
      id: undefined,
      title: "Something went wrong",
      description: "boom",
      type: "error",
    })
    notifyError("boom", "Custom")
    expect(toastManager.add).toHaveBeenCalledWith(
      expect.objectContaining({ title: "Custom", type: "error" })
    )

    notifySuccess("ok", "done")
    expect(toastManager.add).toHaveBeenCalledWith({
      id: undefined,
      title: "ok",
      description: "done",
      type: "success",
    })

    notifyInfo("info", "body", "i1")
    expect(toastManager.add).toHaveBeenCalledWith({
      id: "i1",
      title: "info",
      description: "body",
      type: "info",
    })

    notifyProgress("p1", "Working", "…")
    expect(toastManager.add).toHaveBeenCalledWith({
      id: "p1",
      title: "Working",
      description: "…",
      type: "loading",
    })
    notifyProgress("p1", "Done", "finished", true)
    expect(toastManager.add).toHaveBeenCalledWith({
      id: "p1",
      title: "Done",
      description: "finished",
      type: "success",
    })

    notifyDismiss("p1")
    expect(toastManager.close).toHaveBeenCalledWith("p1")
  })

  it("gives two errors (and two successes) their own toasts", () => {
    notifyError("first")
    notifyError("second")
    notifySuccess("a")
    notifySuccess("b")
    // No shared id: the toast manager makes a fresh one per call, so none replaces another
    // and each runs its own timeout.
    const ids = toastManager.add.mock.calls.map(([t]) => t.id)
    expect(ids).toEqual([undefined, undefined, undefined, undefined])
  })

  it("turns the runtime spinner into the error instead of leaving it", () => {
    notifyProgress(RUNTIME_TOAST_ID, "Starting runtime")
    notifyError("did not become healthy", "Runtime error", RUNTIME_TOAST_ID)
    expect(toastManager.add).toHaveBeenLastCalledWith({
      id: RUNTIME_TOAST_ID,
      title: "Runtime error",
      description: "did not become healthy",
      type: "error",
    })
  })

  it("passes buttons and a timeout through, and clears old buttons on reuse", () => {
    const onClick = vi.fn()
    notify({
      id: "e1",
      title: "Failed",
      type: "error",
      actions: [{ label: "Copy diagnostics", onClick }],
      timeout: 12_000,
    })
    expect(toastManager.add).toHaveBeenLastCalledWith(
      expect.objectContaining({
        id: "e1",
        data: { actions: [{ label: "Copy diagnostics", onClick }] },
        timeout: 12_000,
      })
    )
    // Same id without actions: `data` is set (to nothing), so the buttons go away.
    notify({ id: "e1", title: "Retrying" })
    const [last] = toastManager.add.mock.calls.at(-1)!
    expect(last).toHaveProperty("data", undefined)
    expect(last).not.toHaveProperty("timeout")
  })

  it("updates only an existing toast", () => {
    notifyUpdate(RUNTIME_TOAST_ID, { title: "Runtime ready", type: "success" })
    expect(toastManager.update).toHaveBeenCalledWith(RUNTIME_TOAST_ID, {
      title: "Runtime ready",
      type: "success",
    })
    // A runtime error's Open logs / Copy diagnostics buttons do not stay on "ready".
    expect(toastManager.update.mock.calls[0]![1]).toHaveProperty(
      "data",
      undefined
    )
    expect(toastManager.add).not.toHaveBeenCalled()
  })
})
