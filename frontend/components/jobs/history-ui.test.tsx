import { beforeEach, describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { JobHistoryItem } from "@/lib/host"
import {
  makeGalleryItem,
  makeGalleryRecipe,
  makeHistorySummary,
  makeJob,
  makeJobHistoryItem,
} from "@/test/fixtures"
import type { HostFns } from "@/test/mocks/host"

const clipboard = { writeText: vi.fn(() => Promise.resolve()) }
const notifySuccess = vi.fn()
const notifyError = vi.fn()
const parseGalleryRecipe = vi.fn<HostFns["parseGalleryRecipe"]>(() => null)
const retryJob = vi.fn<HostFns["retryJob"]>(async (id) => makeJob({ id }))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    gallerySrc: (p: string) => `asset://${p}`,
    parseGalleryRecipe: (...a: Parameters<typeof parseGalleryRecipe>) =>
      parseGalleryRecipe(...a),
    retryJob: (...a: Parameters<typeof retryJob>) => retryJob(...a),
  })
})

vi.mock("@/lib/notify", () => ({
  notifySuccess: (...a: Parameters<typeof notifySuccess>) =>
    notifySuccess(...a),
  notifyError: (...a: Parameters<typeof notifyError>) => notifyError(...a),
}))

const copyDiagnostics = vi.fn(async (_error?: unknown) => {})
const openLogs = vi.fn(async () => {})
const notifyHostError = vi.fn()
vi.mock("@/lib/host-error", () => ({
  copyDiagnostics: (error?: unknown) => copyDiagnostics(error),
  openLogs: () => openLogs(),
  notifyHostError: (...a: unknown[]) => notifyHostError(...a),
}))

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => {
    const actual =
      await importOriginal<
        typeof import("@/components/studio/slices/session-persist")
      >()
    return { ...actual, bindSessionPersist: vi.fn() }
  }
)

import { useStudioStore } from "@/components/studio/store"
import { HistoryDetail, HistoryRow } from "./history-ui"

async function waitForNotify() {
  await vi.waitFor(() => {
    expect(notifyError).toHaveBeenCalledWith("Could not copy")
  })
}

function hist(partial: Partial<JobHistoryItem> = {}): JobHistoryItem {
  return makeJobHistoryItem({
    jobId: "hist-row-1",
    label: "Shot",
    updatedAt: 10,
    ...partial,
  })
}

/** A finished generate's image, with the prompt and settings its record holds. */
const image = makeGalleryItem({
  id: "thumb-detail",
  jobId: "hist-detail-1",
  path: "/a.png",
})

describe("HistoryRow", () => {
  beforeEach(() => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: clipboard,
    })
    clipboard.writeText.mockReset().mockResolvedValue(undefined)
  })

  it("selects via click/keyboard and deletes", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const onDelete = vi.fn()
    render(
      <HistoryRow
        item={hist({
          galleryItems: [{ ...image, thumbnailPath: "/t.png" }],
          status: "failed",
          summary: makeHistorySummary({ metaLine: "1×1 · seed 2" }),
        })}
        selected
        onSelect={onSelect}
        onDelete={onDelete}
      />
    )
    const row = screen.getByRole("button", { name: /^Shot/ })
    expect(row).toHaveAttribute("aria-current", "true")
    expect(row).toHaveTextContent("1×1 · seed 2")
    await user.click(row)
    expect(onSelect).toHaveBeenCalledTimes(1)
    row.focus()
    await user.keyboard("{Enter}")
    await user.keyboard(" ")
    expect(onSelect).toHaveBeenCalledTimes(3)
    await user.click(
      screen.getByRole("button", { name: "Remove Shot from history" })
    )
    expect(onDelete).toHaveBeenCalledWith(false)
    expect(onSelect).toHaveBeenCalledTimes(3)
  })

  it("reaches and presses Remove by keyboard without selecting the row", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const onDelete = vi.fn()
    render(
      <HistoryRow
        item={hist()}
        selected={false}
        onSelect={onSelect}
        onDelete={onDelete}
      />
    )
    const row = screen.getByRole("button", { name: /^Shot/ })
    expect(row).not.toHaveAttribute("aria-current")
    // Select and Remove are siblings, not nested: Tab goes row → Remove.
    await user.tab()
    expect(row).toHaveFocus()
    await user.tab()
    const remove = screen.getByRole("button", {
      name: "Remove Shot from history",
    })
    expect(remove).toHaveFocus()
    expect(row).not.toContainElement(remove)
    await user.keyboard("{Enter}")
    expect(onDelete).toHaveBeenCalledTimes(1)
    await user.keyboard(" ")
    expect(onDelete).toHaveBeenCalledTimes(2)
    expect(onSelect).not.toHaveBeenCalled()
  })

  it("removes the focused row with Delete, Shift+Delete keeping images", async () => {
    const user = userEvent.setup()
    const onDelete = vi.fn()
    render(
      <HistoryRow
        item={hist()}
        selected={false}
        onSelect={() => {}}
        onDelete={onDelete}
      />
    )
    screen.getByRole("button", { name: /^Shot/ }).focus()
    await user.keyboard("{Delete}")
    expect(onDelete).toHaveBeenLastCalledWith(false)
    await user.keyboard("{Shift>}{Delete}{/Shift}")
    expect(onDelete).toHaveBeenLastCalledWith(true)
  })

  it("renders glyph when no thumb", () => {
    render(
      <HistoryRow
        item={hist({ kind: "prompt-tools", jobId: "no-thumb", updatedAt: 11 })}
        selected={false}
        onSelect={() => {}}
        onDelete={() => {}}
      />
    )
    expect(screen.getByText("Shot")).toBeTruthy()
  })
})

describe("HistoryDetail", () => {
  beforeEach(() => {
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: clipboard,
    })
    clipboard.writeText.mockReset().mockResolvedValue(undefined)
    notifySuccess.mockReset()
    notifyError.mockReset()
    notifyHostError.mockReset()
    retryJob.mockReset().mockImplementation(async (id) => makeJob({ id }))
    parseGalleryRecipe.mockReset().mockReturnValue(null)
    useStudioStore.setState({
      handleReuseGallerySettings: vi.fn(),
      setQueueExpandOpen: vi.fn(),
    } as never)
  })

  it("a finished image job shows its error, size and seed; Copy prompt copies and Reuse all settings reuses", async () => {
    const reuse = vi.fn()
    const setOpen = vi.fn()
    useStudioStore.setState({
      handleReuseGallerySettings: reuse,
      setQueueExpandOpen: setOpen,
    } as never)
    parseGalleryRecipe.mockReturnValue(
      makeGalleryRecipe({ values: { seed: 9 } })
    )
    vi.stubGlobal("navigator", { ...navigator, clipboard })
    render(
      <HistoryDetail
        item={hist({
          jobId: "hist-detail-1",
          updatedAt: 99,
          galleryItems: [image],
          error: "boom",
          status: "failed",
          summary: makeHistorySummary({
            prompt: "hello prompt",
            sizeLabel: "512×512",
            seedLabel: "9",
          }),
        })}
      />
    )
    expect(screen.getByText("boom")).toBeTruthy()
    expect(screen.getByText(/512/)).toBeTruthy()
    expect(screen.getByText(/seed/)).toBeTruthy()

    fireEvent.click(screen.getByRole("button", { name: /Copy prompt/i }))
    await vi.waitFor(() => {
      expect(notifySuccess).toHaveBeenCalledWith("Copied")
    })
    expect(clipboard.writeText).toHaveBeenCalledWith("hello prompt")

    fireEvent.click(screen.getByRole("button", { name: /Reuse all settings/i }))
    expect(reuse).toHaveBeenCalled()
    // Reusing closes the queue dialog so the studio shows the settings.
    expect(setOpen).toHaveBeenCalledWith(false)
  })

  it("a copy the clipboard refuses says so", async () => {
    vi.stubGlobal("navigator", { ...navigator, clipboard })
    clipboard.writeText.mockRejectedValueOnce(undefined)
    render(
      <HistoryDetail
        item={hist({
          jobId: "copy-fails",
          updatedAt: 99,
          summary: makeHistorySummary({ prompt: "hello prompt" }),
        })}
      />
    )
    fireEvent.click(screen.getByRole("button", { name: /Copy prompt/i }))
    await waitForNotify()
  })

  it("a Prompt Enhancer job shows input and output, or says no output was stored", () => {
    const { rerender } = render(
      <HistoryDetail
        item={hist({
          jobId: "enhance-1",
          updatedAt: 100,
          kind: "prompt-tools",
          summary: makeHistorySummary({
            isEnhance: true,
            inputPrompt: "in",
            outputPrompt: "out",
            prompt: "out",
          }),
        })}
      />
    )
    expect(screen.getByText("Input")).toBeTruthy()
    expect(screen.getByText("Output")).toBeTruthy()

    rerender(
      <HistoryDetail
        item={hist({
          jobId: "enhance-2",
          updatedAt: 101,
          kind: "prompt-tools",
          summary: makeHistorySummary({
            isEnhance: true,
            inputPrompt: "in",
            outputPrompt: "",
          }),
        })}
      />
    )
    expect(screen.getByText(/No enhanced prompt stored/)).toBeTruthy()

    // No stored input: only the output is shown.
    rerender(
      <HistoryDetail
        item={hist({
          jobId: "enhance-blank",
          updatedAt: 106,
          kind: "prompt-tools",
          summary: makeHistorySummary({
            isEnhance: true,
            outputPrompt: "out",
            prompt: "out",
          }),
        })}
      />
    )
    expect(screen.queryByText("Input")).toBeNull()
  })

  it("an image-to-prompt job shows the prompt it wrote; a job with none says so", () => {
    const { rerender } = render(
      <HistoryDetail
        item={hist({
          jobId: "i2p-1",
          updatedAt: 102,
          kind: "prompt-tools",
          summary: makeHistorySummary({
            inputImagePath: "/in.png",
            outputPrompt: "from img",
            prompt: "from img",
          }),
        })}
      />
    )
    expect(screen.getByText("Prompt")).toBeTruthy()
    expect(screen.getByLabelText("Copy prompt")).toBeTruthy()

    rerender(
      <HistoryDetail item={hist({ jobId: "empty-1", updatedAt: 103 })} />
    )
    expect(screen.getByText(/No prompt stored/)).toBeTruthy()
  })

  it("offers Copy prompt only with a prompt, and Reuse all settings only with saved settings", () => {
    parseGalleryRecipe.mockReturnValueOnce(
      makeGalleryRecipe({ prompt: "", values: { width: 1, height: 1 } })
    )
    const { rerender } = render(
      <HistoryDetail
        item={hist({
          jobId: "reuse-only",
          updatedAt: 104,
          galleryItems: [image],
          summary: makeHistorySummary({ sizeLabel: "1×1" }),
        })}
      />
    )
    expect(screen.queryByRole("button", { name: /Copy prompt/i })).toBeNull()
    expect(
      screen.getByRole("button", { name: /Reuse all settings/i })
    ).toBeTruthy()

    parseGalleryRecipe.mockReturnValue(null)
    rerender(
      <HistoryDetail
        item={hist({
          jobId: "copy-only",
          updatedAt: 108,
          galleryItems: [image],
          summary: makeHistorySummary({ prompt: "only copy" }),
        })}
      />
    )
    expect(screen.getByRole("button", { name: /Copy prompt/i })).toBeTruthy()
    expect(
      screen.queryByRole("button", { name: /Reuse all settings/i })
    ).toBeNull()
  })

  it("shows a failed job's stored prompt and queues it again with Retry", async () => {
    const user = userEvent.setup()
    render(
      <HistoryDetail
        item={hist({
          jobId: "oom-retry",
          status: "failed",
          error: "torch.OutOfMemoryError: Allocation on device",
          summary: makeHistorySummary({
            prompt: "a red fox in the snow",
            sizeLabel: "832×1216",
            seedLabel: "42",
            canRetry: true,
          }),
        })}
      />
    )
    // No image was saved, yet the prompt it was queued with is shown.
    expect(screen.getByText("a red fox in the snow")).toBeInTheDocument()
    expect(screen.queryByText(/No prompt stored/)).toBeNull()
    expect(screen.getByText("seed 42")).toBeInTheDocument()

    await user.click(screen.getByRole("button", { name: /^Retry$/ }))
    expect(retryJob).toHaveBeenCalledWith("oom-retry")
    await vi.waitFor(() =>
      expect(notifySuccess).toHaveBeenCalledWith("Queued again")
    )
    expect(screen.getByRole("button", { name: /^Retry$/ })).toBeEnabled()
  })

  it("is busy while a Retry is out, and says why one failed", async () => {
    const user = userEvent.setup()
    let reject!: (e: Error) => void
    retryJob.mockImplementationOnce(
      () =>
        new Promise((_, r) => {
          reject = r
        })
    )
    render(
      <HistoryDetail
        item={hist({
          jobId: "cancelled-1",
          status: "cancelled",
          summary: makeHistorySummary({ prompt: "p", canRetry: true }),
        })}
      />
    )
    const retry = screen.getByRole("button", { name: /^Retry$/ })
    await user.click(retry)
    expect(retry).toBeDisabled()
    const error = new Error("Install blueprint models first (0/1)")
    reject(error)
    await vi.waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        error,
        "Couldn't retry the job"
      )
    )
    await vi.waitFor(() => expect(retry).toBeEnabled())
    expect(notifySuccess).not.toHaveBeenCalled()
  })

  it("offers Retry only where the host says the job can be queued again", () => {
    render(
      <HistoryDetail
        item={hist({
          status: "failed",
          error: "boom",
          summary: makeHistorySummary({ prompt: "p" }),
        })}
      />
    )
    expect(screen.queryByRole("button", { name: /^Retry$/ })).toBeNull()
  })

  it("shows a partly saved batch's note as a warning, not an error", () => {
    const note = "Saved 1 of 2 images. Not saved: b.png: HTTP 404"
    const { rerender } = render(
      <HistoryDetail
        item={hist({ jobId: "partial-1", updatedAt: 200, error: note })}
      />
    )
    expect(screen.getByText(note).className).toContain(
      "text-warning-foreground"
    )
    expect(
      screen.getByRole("button", { name: /Copy diagnostics/ })
    ).toBeTruthy()
    rerender(
      <HistoryDetail
        item={hist({
          jobId: "failed-1",
          updatedAt: 201,
          status: "failed",
          error: "boom",
        })}
      />
    )
    expect(screen.getByText("Generate failed").className).toContain(
      "text-destructive"
    )
    expect(screen.getByText("boom")).toBeTruthy()
  })

  it("explains a failed job in plain words with diagnostics and logs", async () => {
    const user = userEvent.setup()
    const { isTauri } = await import("@/lib/host")
    vi.mocked(isTauri).mockReturnValue(true)
    const raw =
      "ComfyUI failed in KSampler: torch.OutOfMemoryError: Allocation on device"
    render(
      <HistoryDetail
        item={hist({
          jobId: "oom-1",
          updatedAt: 300,
          status: "failed",
          error: raw,
        })}
      />
    )
    expect(screen.getByText("Your GPU ran out of memory")).toBeTruthy()
    expect(screen.getByText(/smaller image size/)).toBeTruthy()
    // The raw ComfyUI line is for diagnostics only.
    expect(screen.queryByText(raw)).toBeNull()

    await user.click(screen.getByRole("button", { name: /Copy diagnostics/ }))
    expect(copyDiagnostics).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "out-of-memory", detail: raw })
    )
    await user.click(screen.getByRole("button", { name: /Open logs/ }))
    expect(openLogs).toHaveBeenCalled()
    vi.mocked(isTauri).mockReturnValue(false)
  })
})
