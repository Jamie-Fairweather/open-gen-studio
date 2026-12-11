import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

const host = vi.hoisted(() => ({
  isTauri: vi.fn(() => true),
  openLogsDir: vi.fn(async () => "C:/logs"),
  collectDiagnostics: vi.fn(async () => "Open Gen Studio diagnostics\nApp: v1"),
}))
vi.mock("@/lib/host", () => host)

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

import { notify, notifyError, notifySuccess } from "@/lib/notify"
import { explainError } from "@/lib/explain-error"
import {
  copyDiagnostics,
  diagnosticsText,
  errorActions,
  HOST_ERROR_TIMEOUT_MS,
  notifyHostError,
  openLogs,
} from "./host-error"

const writeText = vi.fn(async (_text: string) => {})

beforeEach(() => {
  vi.clearAllMocks()
  host.isTauri.mockReturnValue(true)
  vi.stubGlobal("navigator", { clipboard: { writeText } })
})

afterEach(() => {
  vi.unstubAllGlobals()
})

const OOM =
  "ComfyUI failed in KSampler: torch.OutOfMemoryError: Allocation on device"

describe("notifyHostError", () => {
  it("shows the plain-words error with Open logs and Copy diagnostics", () => {
    const explained = notifyHostError(OOM, "Generation failed", {
      id: "job-error:j1",
    })
    expect(explained.kind).toBe("out-of-memory")
    expect(notify).toHaveBeenCalledWith({
      id: "job-error:j1",
      title: "Your GPU ran out of memory",
      description: expect.stringContaining("Try a smaller image size"),
      type: "error",
      actions: [
        { label: "Open logs", onClick: expect.any(Function) },
        {
          label: "Copy diagnostics",
          onClick: expect.any(Function),
          keepOpen: true,
        },
      ],
      timeout: HOST_ERROR_TIMEOUT_MS,
    })
    // The raw ComfyUI line never reaches the toast text.
    const [toast] = vi.mocked(notify).mock.calls[0]!
    expect(toast.description).not.toContain("torch")
  })

  it("uses the given title for an unknown error and reads Error objects", () => {
    notifyHostError(new Error("Folder not found: D:/x"), "Could not save")
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Could not save",
        description: expect.stringContaining("Folder not found: D:/x"),
      })
    )
  })

  it("puts a note between the message and the next step", () => {
    notifyHostError(new Error("Blueprint file is corrupt"), "Couldn't load", {
      note: "Still using Flux.",
    })
    const [toast] = vi.mocked(notify).mock.calls[0]!
    expect(toast.description).toMatch(
      /^Blueprint file is corrupt Still using Flux\. If it keeps happening/
    )
    expect(toast.id).toBeUndefined()
  })

  it("offers only Copy diagnostics outside the desktop app", () => {
    host.isTauri.mockReturnValue(false)
    expect(errorActions(explainError(OOM)).map((a) => a.label)).toEqual([
      "Copy diagnostics",
    ])
  })
})

describe("toast buttons", () => {
  it("Open logs opens the log folder, and says so when it cannot", async () => {
    const [openButton] = errorActions(explainError(OOM))
    openButton!.onClick()
    await vi.waitFor(() => expect(host.openLogsDir).toHaveBeenCalledTimes(1))

    host.openLogsDir.mockRejectedValueOnce(new Error("no explorer"))
    await openLogs()
    expect(notifyError).toHaveBeenCalledWith(
      "no explorer",
      "Could not open logs folder"
    )
  })

  it("Copy diagnostics copies the error and the host report", async () => {
    const explained = explainError(OOM, "Generation failed")
    const copyButton = errorActions(explained).at(-1)!
    copyButton.onClick()
    await vi.waitFor(() => expect(writeText).toHaveBeenCalledTimes(1))
    const text = writeText.mock.calls[0]![0]
    expect(text).toContain("Error kind: out-of-memory")
    expect(text).toContain(`Error text: ${OOM}`)
    expect(text).toContain("Open Gen Studio diagnostics")
    expect(notifySuccess).toHaveBeenCalledWith(
      "Diagnostics copied",
      expect.any(String)
    )
  })
})

describe("copyDiagnostics", () => {
  it("still copies the error when the host report fails", async () => {
    host.collectDiagnostics.mockRejectedValueOnce(new Error("db locked"))
    await copyDiagnostics(explainError("boom"))
    expect(writeText.mock.calls[0]![0]).toContain(
      "(could not collect the host report: db locked)"
    )
  })

  it("works without the desktop app and with no error", async () => {
    host.isTauri.mockReturnValue(false)
    await copyDiagnostics()
    expect(host.collectDiagnostics).not.toHaveBeenCalled()
    expect(writeText).toHaveBeenCalledWith(
      "(not running in the desktop app: no host report)"
    )
  })

  it("says so when the clipboard refuses", async () => {
    writeText.mockRejectedValueOnce(new Error("denied"))
    await copyDiagnostics()
    expect(notifyError).toHaveBeenCalledWith(
      "denied",
      "Could not copy diagnostics"
    )
  })
})

describe("diagnosticsText", () => {
  it("puts what the user saw and the raw error above the host report", () => {
    expect(diagnosticsText(explainError(""), "report\n")).toBe(
      [
        "Error kind: unknown",
        "Shown: Something went wrong - No details were given.",
        "Error text: (none)",
        "",
        "report",
      ].join("\n")
    )
    expect(diagnosticsText(null, " report ")).toBe("report")
  })
})
