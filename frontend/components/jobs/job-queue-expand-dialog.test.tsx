import { beforeEach, describe, expect, it, vi } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { JobHistoryItem, JobHistoryPage, JobQueueItem } from "@/lib/host"
import type { UndoableDelete } from "@/lib/undo-delete"
import { makeHistorySummary, makeJobHistoryItem } from "@/test/fixtures"
import type { HostFns } from "@/test/mocks/host"

/** Most tests hand over the whole history; `historyPage` wraps it as one host page. */
const listJobHistory = vi.fn(async (): Promise<JobHistoryItem[]> => [])
const historyPage = vi.fn<HostFns["listJobHistory"]>()

/** All of `rows` as the only page, with counts the way the host computes them. */
function onePage(rows: JobHistoryItem[]): JobHistoryPage {
  return {
    items: rows,
    next: null,
    total: rows.length,
    purgeable: rows.filter(
      (r) => r.status === "cancelled" || r.status === "failed"
    ).length,
  }
}
const deleteJobHistoryItem = vi.fn<HostFns["deleteJobHistoryItem"]>(
  async () => {}
)
const clearJobHistory = vi.fn<HostFns["clearJobHistory"]>(async () => {})
const clearJobQueue = vi.fn<HostFns["clearJobQueue"]>(async () => ({
  seq: 1,
  items: [],
}))
const onJobHistory = vi.fn<HostFns["onJobHistory"]>(async () => () => {})
const notifyError = vi.fn()
const notifySuccess = vi.fn()
let historyHandler: (() => void) | null = null

// The Undo window itself is covered in lib/undo-delete.test.ts; here we only
// capture what the dialog schedules and drive commit / undo by hand.
const scheduled: UndoableDelete[] = []
const pendingKeys = new Set<string>()

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/undo-delete", () => ({
  scheduleUndoableDelete: (d: UndoableDelete) => {
    scheduled.push(d)
    pendingKeys.add(d.key)
  },
  isDeletePending: (key: string) => pendingKeys.has(key),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return {
    ...createHostMock({
      listJobHistory: (...a: Parameters<HostFns["listJobHistory"]>) =>
        historyPage(...a),
      deleteJobHistoryItem: (...a: Parameters<typeof deleteJobHistoryItem>) =>
        deleteJobHistoryItem(...a),
      clearJobHistory: (...a: Parameters<typeof clearJobHistory>) =>
        clearJobHistory(...a),
      onJobHistory: (h: () => void) => {
        historyHandler = h
        return onJobHistory(h)
      },
      clearJobQueue: (...a: Parameters<typeof clearJobQueue>) =>
        clearJobQueue(...a),
      gallerySrc: (p: string) => `asset://${p}`,
      parseGalleryRecipe: () => null,
    }),
    // A small page keeps the paging tests to a handful of rows; the logic is
    // the same at 5 as at the real 100, and rendering 150 rows was slow.
    HISTORY_PAGE_SIZE: 5,
  }
})

vi.mock("@/lib/notify", () => ({
  notifyError: (...a: Parameters<typeof notifyError>) => notifyError(...a),
  notifySuccess: (...a: Parameters<typeof notifySuccess>) =>
    notifySuccess(...a),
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

vi.mock("@dnd-kit/sortable", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@dnd-kit/sortable")>()
  return {
    ...actual,
    useSortable: () => ({
      attributes: {},
      listeners: {},
      setNodeRef: vi.fn(),
      transform: null,
      transition: undefined,
      isDragging: false,
    }),
  }
})

import { useStudioStore } from "@/components/studio/store"
import { HISTORY_PAGE_SIZE } from "@/lib/host"
import { JobQueueExpandDialog } from "./job-queue-expand-dialog"

const q = (partial: Partial<JobQueueItem>): JobQueueItem => ({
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

function hist(partial: Partial<JobHistoryItem> = {}): JobHistoryItem {
  return makeJobHistoryItem({
    jobId: "h1",
    label: "Done",
    updatedAt: 1,
    summary: makeHistorySummary({ prompt: "p" }),
    ...partial,
  })
}

function img(id: string, jobId: string) {
  return {
    id,
    jobId,
    path: `/${id}.png`,
    thumbnailPath: null,
    thumbnailRev: 0,
    metadataJson: "{}",
    createdAt: 0,
    favorite: false,
    category: "image" as const,
  }
}

async function openDialog() {
  render(<JobQueueExpandDialog />)
  await act(async () => {
    useStudioStore.setState({ queueExpandOpen: true })
  })
}

async function reopen() {
  await act(async () => {
    useStudioStore.setState({ queueExpandOpen: false })
  })
  await act(async () => {
    useStudioStore.setState({ queueExpandOpen: true })
  })
}

/** Labels of the history rows, top to bottom. */
function rowLabels() {
  return screen
    .getAllByLabelText(/^Remove .* from history$/)
    .map((btn) =>
      btn
        .getAttribute("aria-label")!
        .replace(/^Remove (.*) from history$/, "$1")
    )
}

function removeButtonFor(label: string) {
  const row = screen
    .getAllByLabelText(/^Remove .* from history$/)
    .find((btn) => btn.closest("li")!.textContent!.includes(label))
  return row!
}

async function commitLast() {
  const d = scheduled.at(-1)!
  pendingKeys.delete(d.key)
  await act(async () => {
    await d.commit()
  })
}

async function undoLast() {
  const d = scheduled.at(-1)!
  pendingKeys.delete(d.key)
  await act(async () => {
    d.restore()
  })
}

describe("JobQueueExpandDialog", () => {
  beforeEach(() => {
    listJobHistory.mockReset().mockResolvedValue([])
    historyPage
      .mockReset()
      .mockImplementation(async () => onePage(await listJobHistory()))
    deleteJobHistoryItem.mockReset().mockResolvedValue(undefined)
    clearJobHistory.mockReset().mockResolvedValue(undefined)
    clearJobQueue.mockReset().mockResolvedValue({ seq: 1, items: [] })
    notifyError.mockReset()
    notifySuccess.mockReset()
    historyHandler = null
    scheduled.length = 0
    pendingKeys.clear()
    useStudioStore.setState({
      queueExpandOpen: false,
      jobQueue: [],
      genStep: null,
    })
  })

  it("opens on history when queue empty and loads history", async () => {
    const user = userEvent.setup()
    listJobHistory.mockResolvedValue([
      hist({ jobId: "h1", status: "failed" }),
      hist({ jobId: "h2", status: "cancelled", label: "Cancel" }),
      hist({ jobId: "h3", status: "completed", label: "Ok" }),
    ])
    await openDialog()
    await waitFor(() => expect(listJobHistory).toHaveBeenCalled())
    await waitFor(() =>
      expect(screen.getAllByText("Done").length).toBeGreaterThan(0)
    )

    await user.click(screen.getByRole("tab", { name: /Active/i }))
    expect(screen.getByText("Queue empty.")).toBeTruthy()
    await user.click(screen.getByRole("tab", { name: /History/i }))

    historyHandler?.()
    await waitFor(() =>
      expect(listJobHistory.mock.calls.length).toBeGreaterThan(1)
    )
  })

  it("active tab with jobs and clear", async () => {
    const user = userEvent.setup()
    useStudioStore.setState({
      jobQueue: [q({ jobId: "a", status: "running" }), q({ jobId: "b" })],
      genStep: { jobId: "a", step: 1, max: 5 },
    })
    await openDialog()
    await waitFor(() => expect(screen.getByText("Clear")).toBeTruthy())
    expect(screen.getAllByText("Gen").length).toBeGreaterThan(0)
    await user.click(screen.getByText("Clear"))
    // A job is running, so Clear asks first and offers to keep it.
    const confirm = await screen.findByRole("alertdialog")
    expect(
      within(confirm).getByText(
        "This stops the running job and cancels 1 waiting job."
      )
    ).toBeTruthy()
    expect(clearJobQueue).not.toHaveBeenCalled()
    await user.click(
      within(confirm).getByRole("button", { name: "Clear waiting only" })
    )
    await waitFor(() => expect(clearJobQueue).toHaveBeenCalledWith(true))
  })

  it("removes a row without images at once, with an Undo toast, and selects the next row", async () => {
    const user = userEvent.setup()
    listJobHistory.mockResolvedValue([
      hist({ jobId: "a", label: "RowA", updatedAt: 3 }),
      hist({ jobId: "b", label: "RowB", updatedAt: 2 }),
      hist({ jobId: "c", label: "RowC", updatedAt: 1 }),
    ])
    await openDialog()
    await waitFor(() => expect(rowLabels()).toEqual(["RowA", "RowB", "RowC"]))

    await user.click(screen.getAllByText("RowB")[0]!)
    await user.click(removeButtonFor("RowB"))

    expect(screen.queryByRole("alertdialog")).toBeNull()
    expect(rowLabels()).toEqual(["RowA", "RowC"])
    // Detail pane follows the selection to the next row.
    expect(screen.getAllByText("RowC").length).toBeGreaterThan(1)
    expect(scheduled.at(-1)).toMatchObject({
      key: "history:b",
      title: "Removed from history",
    })
    expect(deleteJobHistoryItem).not.toHaveBeenCalled()

    await commitLast()
    expect(deleteJobHistoryItem).toHaveBeenCalledWith("b", false)
  })

  it("Undo puts the row back in order and a pending row stays hidden across refresh", async () => {
    const user = userEvent.setup()
    const rows = [
      hist({ jobId: "a", label: "RowA", updatedAt: 3 }),
      hist({ jobId: "b", label: "RowB", updatedAt: 2 }),
      hist({ jobId: "c", label: "RowC", updatedAt: 1 }),
    ]
    listJobHistory.mockResolvedValue(rows)
    await openDialog()
    await waitFor(() => expect(rowLabels()).toHaveLength(3))

    await user.click(removeButtonFor("RowB"))
    expect(rowLabels()).toEqual(["RowA", "RowC"])

    // A history refresh while the delete is pending must not bring it back.
    await reopen()
    await waitFor(() => expect(listJobHistory.mock.calls.length).toBe(2))
    await waitFor(() => expect(rowLabels()).toEqual(["RowA", "RowC"]))

    await undoLast()
    expect(rowLabels()).toEqual(["RowA", "RowB", "RowC"])
    expect(deleteJobHistoryItem).not.toHaveBeenCalled()

    // Restore is a no-op when the row is already back.
    await act(async () => {
      scheduled.at(-1)!.restore()
    })
    expect(rowLabels()).toEqual(["RowA", "RowB", "RowC"])

    // Deleting the last row restores it at the end.
    await user.click(removeButtonFor("RowC"))
    expect(rowLabels()).toEqual(["RowA", "RowB"])
    await undoLast()
    expect(rowLabels()).toEqual(["RowA", "RowB", "RowC"])
  })

  it("a row with images asks whether to keep them", async () => {
    const user = userEvent.setup()
    listJobHistory.mockResolvedValue([
      hist({
        jobId: "one",
        label: "OneImg",
        updatedAt: 3,
        galleryItems: [img("i1", "one")],
      }),
      hist({
        jobId: "two",
        label: "TwoImg",
        updatedAt: 2,
        galleryItems: [img("i2", "two"), img("i3", "two")],
      }),
    ])
    await openDialog()
    await waitFor(() => expect(rowLabels()).toHaveLength(2))

    // Cancel leaves everything alone.
    await user.click(removeButtonFor("OneImg"))
    const dialog = screen.getByRole("alertdialog")
    expect(within(dialog).getByText("Delete history item?")).toBeTruthy()
    expect(within(dialog).getByText(/This job made an image\./)).toBeTruthy()
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }))
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull())
    expect(scheduled).toHaveLength(0)

    // Keep image: row goes, image stays.
    await user.click(removeButtonFor("OneImg"))
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: "Keep image",
      })
    )
    expect(scheduled.at(-1)).toMatchObject({
      title: "Removed from history",
      description: "Kept the image in the gallery",
    })
    await commitLast()
    expect(deleteJobHistoryItem).toHaveBeenLastCalledWith("one", false)

    // Delete images: both go (to the Recycle Bin, on the host side).
    await user.click(removeButtonFor("TwoImg"))
    expect(
      within(screen.getByRole("alertdialog")).getByText(/made 2 images/)
    ).toBeTruthy()
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: "Delete images",
      })
    )
    expect(scheduled.at(-1)).toMatchObject({
      title: "Job and 2 images deleted",
      description: undefined,
    })
    await commitLast()
    expect(deleteJobHistoryItem).toHaveBeenLastCalledWith("two", true)
  })

  it("Shift+click removes a row with images without asking and keeps them", async () => {
    const user = userEvent.setup()
    listJobHistory.mockResolvedValue([
      hist({
        jobId: "g",
        label: "WithImg",
        galleryItems: [img("i", "g")],
      }),
    ])
    await openDialog()
    await waitFor(() => expect(rowLabels()).toHaveLength(1))

    await user.keyboard("{Shift>}")
    await user.click(removeButtonFor("WithImg"))
    await user.keyboard("{/Shift}")

    expect(screen.queryByRole("alertdialog")).toBeNull()
    await commitLast()
    expect(deleteJobHistoryItem).toHaveBeenCalledWith("g", false)
    await waitFor(() =>
      expect(screen.getByText("No finished jobs yet.")).toBeTruthy()
    )
  })

  /** History with one failed and one completed job, opened on the History tab. */
  async function openPurgeable() {
    listJobHistory.mockResolvedValue([
      hist({ jobId: "f1", status: "failed", label: "Fail", updatedAt: 4 }),
      hist({ jobId: "c1", status: "completed", label: "Ok", updatedAt: 5 }),
    ])
    await openDialog()
    await waitFor(() =>
      expect(screen.getByText(/Purge cancelled/)).toBeTruthy()
    )
  }

  it("Purge cancelled & failed asks first, then removes only those jobs", async () => {
    const user = userEvent.setup()
    await openPurgeable()

    await user.click(screen.getByText(/Purge cancelled/))
    expect(screen.getByText("Purge cancelled & failed?")).toBeTruthy()
    expect(clearJobHistory).not.toHaveBeenCalled()
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: /Delete/i,
      })
    )
    await waitFor(() => expect(clearJobHistory).toHaveBeenCalledWith(true))
    expect(notifySuccess).toHaveBeenCalledWith("Purged cancelled & failed")
    expect(rowLabels()).toEqual(["Ok"])
  })

  it("cancelling the purge question deletes nothing", async () => {
    const user = userEvent.setup()
    await openPurgeable()
    const before = rowLabels()

    await user.click(screen.getByText(/Purge cancelled/))
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: /Cancel/i,
      })
    )
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull())
    expect(clearJobHistory).not.toHaveBeenCalled()
    expect(rowLabels()).toEqual(before)
  })

  it("a purge that fails says why and keeps every job", async () => {
    const user = userEvent.setup()
    await openPurgeable()
    const before = rowLabels()

    clearJobHistory.mockRejectedValueOnce(new Error("purge fail"))
    await user.click(screen.getByText(/Purge cancelled/))
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: /Delete/i,
      })
    )
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("purge fail"),
        "Couldn't clear cancelled and failed jobs"
      )
    )
    expect(rowLabels()).toEqual(before)

    // A rejection that isn't an Error is explained the same way.
    clearJobHistory.mockRejectedValueOnce("purge bad")
    await user.click(screen.getByText(/Purge cancelled/))
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: /Delete/i,
      })
    )
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("purge bad"),
        "Couldn't clear cancelled and failed jobs"
      )
    )
    expect(rowLabels()).toEqual(before)
    expect(notifySuccess).not.toHaveBeenCalled()
  })

  it("clears pending history timer on close and keeps selected after purge", async () => {
    const user = userEvent.setup()
    vi.useFakeTimers({ shouldAdvanceTime: true })
    listJobHistory.mockResolvedValue([
      hist({ jobId: "ok1", status: "completed", label: "Keep", updatedAt: 20 }),
      hist({ jobId: "bad1", status: "failed", label: "Drop", updatedAt: 21 }),
    ])
    await openDialog()
    await waitFor(() =>
      expect(screen.getAllByText("Keep").length).toBeGreaterThan(0)
    )
    // Select completed, then schedule refresh via history event, then close.
    await user.click(screen.getAllByText("Keep")[0]!)
    historyHandler?.()
    await act(async () => {
      useStudioStore.setState({ queueExpandOpen: false })
    })
    await act(async () => {
      vi.runOnlyPendingTimers()
    })
    vi.useRealTimers()

    await act(async () => {
      useStudioStore.setState({ queueExpandOpen: true })
    })
    await waitFor(() =>
      expect(screen.getAllByText("Keep").length).toBeGreaterThan(0)
    )
    await user.click(screen.getAllByText("Keep")[0]!)
    await user.click(screen.getByText(/Purge cancelled/))
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: /Delete/i,
      })
    )
    await waitFor(() => expect(clearJobHistory).toHaveBeenCalledWith(true))
  })

  it("debounces refresh, shows empty history, and survives a list failure", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    listJobHistory.mockResolvedValue([
      hist({ jobId: "solo", label: "Solo", updatedAt: 7 }),
    ])
    await openDialog()
    await waitFor(() =>
      expect(screen.getAllByText("Solo").length).toBeGreaterThan(0)
    )
    historyHandler?.()
    historyHandler?.()
    await act(async () => {
      vi.advanceTimersByTime(150)
    })
    expect(listJobHistory.mock.calls.length).toBe(2)
    vi.useRealTimers()

    listJobHistory.mockResolvedValue([])
    await reopen()
    await waitFor(() =>
      expect(screen.getByText("No finished jobs yet.")).toBeTruthy()
    )

    listJobHistory.mockRejectedValueOnce(new Error("list fail"))
    await reopen()
    expect((await screen.findByRole("alert")).textContent).toContain(
      "list fail"
    )
    expect(screen.queryByText("No finished jobs yet.")).toBeNull()
  })

  it("shows Loading on the first open instead of No finished jobs yet", async () => {
    let resolve!: (rows: JobHistoryItem[]) => void
    listJobHistory.mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolve = r
        })
    )
    await openDialog()
    expect(screen.getByText("Loading history…")).toBeTruthy()
    expect(screen.queryByText("No finished jobs yet.")).toBeNull()

    await act(async () => {
      resolve([])
    })
    expect(screen.getByText("No finished jobs yet.")).toBeTruthy()
    expect(screen.queryByText("Loading history…")).toBeNull()
  })

  it("shows why History failed to load, and Retry loads it", async () => {
    const user = userEvent.setup()
    listJobHistory.mockRejectedValueOnce(new Error("database is locked"))
    await openDialog()

    const alert = await screen.findByRole("alert")
    expect(alert.textContent).toContain("Couldn't load job history.")
    expect(alert.textContent).toContain("database is locked")
    expect(screen.queryByText("No finished jobs yet.")).toBeNull()

    listJobHistory.mockResolvedValueOnce([hist({ jobId: "r1", label: "Back" })])
    await user.click(within(alert).getByRole("button", { name: "Retry" }))
    await waitFor(() =>
      expect(screen.getAllByText("Back").length).toBeGreaterThan(0)
    )
    expect(screen.queryByRole("alert")).toBeNull()
  })

  it("a failed refresh keeps the rows already shown and says it failed", async () => {
    listJobHistory.mockResolvedValue([hist({ jobId: "k1", label: "Kept" })])
    await openDialog()
    await waitFor(() =>
      expect(screen.getAllByText("Kept").length).toBeGreaterThan(0)
    )

    listJobHistory.mockRejectedValueOnce(new Error("refresh fail"))
    await reopen()
    expect((await screen.findByRole("alert")).textContent).toContain(
      "refresh fail"
    )
    expect(screen.getAllByText("Kept").length).toBeGreaterThan(0)
  })

  it("purging the only row clears the selection", async () => {
    const user = userEvent.setup()
    listJobHistory.mockResolvedValue([
      hist({ jobId: "bad", status: "failed", label: "Bad", updatedAt: 14 }),
      hist({ jobId: "ok", status: "completed", label: "Ok", updatedAt: 15 }),
    ])
    await openDialog()
    await waitFor(() =>
      expect(screen.getAllByText("Bad").length).toBeGreaterThan(0)
    )
    await user.click(screen.getAllByText("Bad")[0]!)
    await user.click(screen.getByText(/Purge cancelled/))
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: /Delete/i,
      })
    )
    await waitFor(() => expect(clearJobHistory).toHaveBeenCalledWith(true))
    await waitFor(() => expect(rowLabels()).toEqual(["Ok"]))

    listJobHistory.mockResolvedValue([
      hist({
        jobId: "only-fail",
        status: "failed",
        label: "OnlyFail",
        updatedAt: 17,
      }),
    ])
    await reopen()
    await waitFor(() =>
      expect(screen.getAllByText("OnlyFail").length).toBeGreaterThan(0)
    )
    await user.click(screen.getByText(/Purge cancelled/))
    await user.click(
      within(screen.getByRole("alertdialog")).getByRole("button", {
        name: /Delete/i,
      })
    )
    await waitFor(() =>
      expect(screen.getByText("No finished jobs yet.")).toBeTruthy()
    )
  })

  /**
   * A host holding `count` finished jobs (`Row0` newest; every 4th failed) that
   * pages like the real one: `limit` rows from the cursor (default
   * `HISTORY_PAGE_SIZE`, 5 here).
   */
  function pagedHost(count: number) {
    const all = Array.from({ length: count }, (_, i) =>
      hist({
        jobId: `j${i}`,
        label: `Row${i}`,
        status: i % 4 === 3 ? "failed" : "completed",
        updatedAt: count - i,
      })
    )
    const purgeable = all.filter((r) => r.status === "failed").length
    historyPage.mockImplementation(async (before, limit) => {
      const from = before?.seq ?? 0
      const to = Math.min(from + (limit ?? HISTORY_PAGE_SIZE), all.length)
      return {
        items: all.slice(from, to),
        next: to < all.length ? { at: all[to - 1]!.updatedAt, seq: to } : null,
        total: all.length,
        purgeable,
      }
    })
  }

  it("pages History: host-wide counts, Show older, and a refresh keeps every loaded row", async () => {
    const user = userEvent.setup()
    pagedHost(8)
    await openDialog()
    await waitFor(() => expect(rowLabels()).toHaveLength(5))
    expect(historyPage).toHaveBeenCalledTimes(1)
    expect(historyPage).toHaveBeenCalledWith(null, 5)
    // Counts cover every page, not only the rows loaded so far.
    const historyTab = screen.getByRole("tab", { name: /History/i })
    expect(historyTab).toHaveTextContent("8")
    expect(screen.getByText(/Purge cancelled/)).toHaveTextContent("2")

    await user.click(screen.getByRole("button", { name: "Show older" }))
    await waitFor(() => expect(rowLabels()).toHaveLength(8))
    expect(historyPage).toHaveBeenLastCalledWith({ at: 4, seq: 5 })
    expect(rowLabels().at(-1)).toBe("Row7")
    expect(screen.queryByRole("button", { name: "Show older" })).toBeNull()

    // A history event reloads from the top, as far as the user had scrolled.
    historyPage.mockClear()
    act(() => historyHandler?.())
    await waitFor(() => expect(historyPage).toHaveBeenCalledTimes(1))
    expect(historyPage).toHaveBeenCalledWith(null, 8)
    await waitFor(() => expect(rowLabels()).toHaveLength(8))

    // A row waiting out its Undo window leaves the counts too, and comes back once.
    await user.click(removeButtonFor("Row7"))
    expect(historyTab).toHaveTextContent("7")
    expect(screen.getByText(/Purge cancelled/)).toHaveTextContent("1")
    await undoLast()
    await act(async () => {
      scheduled.at(-1)!.restore()
    })
    expect(historyTab).toHaveTextContent("8")
    expect(screen.getByText(/Purge cancelled/)).toHaveTextContent("2")
  })

  it("a failed Show older keeps the button for a retry", async () => {
    const user = userEvent.setup()
    pagedHost(6)
    await openDialog()
    await waitFor(() => expect(rowLabels()).toHaveLength(5))
    historyPage.mockRejectedValueOnce(new Error("older fail"))
    await user.click(screen.getByRole("button", { name: "Show older" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("older fail"),
        "Couldn't load older jobs"
      )
    )
    expect(screen.getByRole("button", { name: "Show older" })).toBeEnabled()
    expect(rowLabels()).toHaveLength(5)

    await user.click(screen.getByRole("button", { name: "Show older" }))
    await waitFor(() => expect(rowLabels()).toHaveLength(6))
  })
})
