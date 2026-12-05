/** @vitest-environment jsdom */
import { act, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { AvailableUpdate, UpdateProgress } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"

const host = vi.hoisted(() => ({
  progress: null as ((p: UpdateProgress) => void) | null,
}))
const flush = vi.hoisted(() => ({ flushBeforeExit: vi.fn(async () => {}) }))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    onUpdateProgress: vi.fn(async (handler: (p: UpdateProgress) => void) => {
      host.progress = handler
      return () => {}
    }),
  })
})
vi.mock("@/lib/notify", () => ({ notify: vi.fn(), notifyDismiss: vi.fn() }))
vi.mock("@/lib/host-error", async (importOriginal) => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return {
    ...(await importOriginal<typeof import("@/lib/host-error")>()),
    notifyHostError: createHostErrorMock().notifyHostError,
  }
})
vi.mock("@/components/studio/bootstrap/close-flush", () => flush)

import * as hostModule from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import {
  checkForUpdates,
  getUpdaterSnapshot,
  resetUpdater,
} from "@/lib/updater"
import { UpdateDialog } from "./update-dialog"

const host$ = vi.mocked(hostModule)

const UPDATE: AvailableUpdate = {
  version: "0.3.0",
  currentVersion: "0.2.2",
  notes: "## Fixed\n\n- The gallery opens faster.",
}

/** Render the dialog with `update` found by a Settings check (which opens it). */
async function renderOffer(update: AvailableUpdate = UPDATE) {
  host$.checkForUpdate.mockResolvedValue(update)
  render(<UpdateDialog />)
  await act(() => checkForUpdates({ manual: true }))
  await screen.findByRole("dialog")
}

beforeEach(() => {
  vi.clearAllMocks()
  resetUpdater()
  host.progress = null
  host$.getUpdateChannel.mockResolvedValue("direct")
  host$.getUpdateBlocker.mockResolvedValue("none")
  host$.downloadUpdate.mockResolvedValue(undefined)
  host$.installUpdate.mockResolvedValue(undefined)
  host$.setSetting.mockResolvedValue(undefined)
})

describe("UpdateDialog", () => {
  it("stays closed until there is an update to show", () => {
    render(<UpdateDialog />)
    expect(screen.queryByRole("dialog")).toBeNull()
  })

  it("shows the version, the release notes and the three choices", async () => {
    await renderOffer()
    expect(screen.getByText("Version 0.3.0 is available")).toBeTruthy()
    expect(screen.getByText("You have version 0.2.2.")).toBeTruthy()
    expect(screen.getByText(/The gallery opens faster/)).toBeTruthy()
    expect(
      screen.getByRole("button", { name: "Install and restart" })
    ).toBeTruthy()
    expect(screen.getByRole("button", { name: "Later" })).toBeTruthy()
    expect(
      screen.getByRole("button", { name: "Skip this version" })
    ).toBeTruthy()
    await expectNoAxeViolations()
  })

  it("says so when the release has no notes", async () => {
    await renderOffer({ ...UPDATE, notes: "" })
    expect(screen.getByText("This release has no notes.")).toBeTruthy()
  })

  it("Escape closes the dialog and keeps the offer", async () => {
    const user = userEvent.setup()
    await renderOffer()
    await user.keyboard("{Escape}")
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
    expect(getUpdaterSnapshot().state.status).toBe("available")
  })

  it("Later closes the dialog and keeps the offer", async () => {
    const user = userEvent.setup()
    await renderOffer()
    await user.click(screen.getByRole("button", { name: "Later" }))
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
    expect(getUpdaterSnapshot().state.status).toBe("available")
  })

  it("Skip this version remembers it and closes", async () => {
    const user = userEvent.setup()
    await renderOffer()
    await user.click(screen.getByRole("button", { name: "Skip this version" }))
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
    expect(host$.setSetting).toHaveBeenCalledWith(
      "update_skipped_version",
      "0.3.0"
    )
  })

  it("says plainly when the skip can't be saved", async () => {
    const user = userEvent.setup()
    host$.setSetting.mockRejectedValue(new Error("db locked"))
    await renderOffer()
    await user.click(screen.getByRole("button", { name: "Skip this version" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        expect.any(Error),
        "Couldn't skip this version"
      )
    )
  })

  it("downloads with progress, writes the session, then installs", async () => {
    const user = userEvent.setup()
    let finish!: () => void
    host$.downloadUpdate.mockReturnValue(
      new Promise<void>((resolve) => {
        finish = resolve
      })
    )
    await renderOffer()
    await user.click(
      screen.getByRole("button", { name: "Install and restart" })
    )
    await waitFor(() => expect(host$.downloadUpdate).toHaveBeenCalled())
    act(() =>
      host.progress!({ downloaded: 5 * 1024 ** 2, total: 20 * 1024 ** 2 })
    )
    expect(screen.getByText("Downloading… 5.0 MB of 20.0 MB")).toBeTruthy()
    expect(
      screen.getByRole("progressbar", { name: "Update download" })
    ).toBeTruthy()
    expect(flush.flushBeforeExit).not.toHaveBeenCalled()

    act(() => finish())
    expect(
      await screen.findByText(/closes now and opens again in version 0.3.0/)
    ).toBeTruthy()
    expect(flush.flushBeforeExit).toHaveBeenCalledTimes(1)
    expect(host$.installUpdate).toHaveBeenCalledTimes(1)
    expect(flush.flushBeforeExit.mock.invocationCallOrder[0]!).toBeLessThan(
      host$.installUpdate.mock.invocationCallOrder[0]!
    )
  })

  it("shows a download of unknown size by bytes alone", async () => {
    const user = userEvent.setup()
    host$.downloadUpdate.mockReturnValue(new Promise(() => {}))
    await renderOffer()
    await user.click(
      screen.getByRole("button", { name: "Install and restart" })
    )
    await waitFor(() => expect(host$.downloadUpdate).toHaveBeenCalled())
    act(() => host.progress!({ downloaded: 2048, total: null }))
    expect(screen.getByText("Downloading… 2.0 KB")).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Hide" }))
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
  })

  it("asks before stopping a running job, then waits for it", async () => {
    const user = userEvent.setup()
    host$.getUpdateBlocker.mockResolvedValue("gpuJob")
    await renderOffer()
    await user.click(
      screen.getByRole("button", { name: "Install and restart" })
    )
    expect(
      await screen.findByText(
        /A job is running\..*Install after the current job\?/
      )
    ).toBeTruthy()
    expect(host$.downloadUpdate).not.toHaveBeenCalled()

    await user.click(
      screen.getByRole("button", { name: "Install after the job" })
    )
    expect(
      await screen.findByText(/Waiting for the current job to finish/)
    ).toBeTruthy()
    await expectNoAxeViolations()

    await user.click(screen.getByRole("button", { name: "Don't wait" }))
    expect(
      await screen.findByRole("button", { name: "Install and restart" })
    ).toBeTruthy()
  })

  it("names a running download, and Not now goes back to the offer", async () => {
    const user = userEvent.setup()
    host$.getUpdateBlocker.mockResolvedValue("download")
    await renderOffer()
    await user.click(
      screen.getByRole("button", { name: "Install and restart" })
    )
    expect(
      await screen.findByRole("button", { name: "Install after the download" })
    ).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Not now" }))
    expect(
      await screen.findByRole("button", { name: "Install and restart" })
    ).toBeTruthy()
  })

  it("Hide while waiting closes the dialog but keeps waiting", async () => {
    const user = userEvent.setup()
    host$.getUpdateBlocker.mockResolvedValue("gpuJob")
    await renderOffer()
    await user.click(
      screen.getByRole("button", { name: "Install and restart" })
    )
    await user.click(
      await screen.findByRole("button", { name: "Install after the job" })
    )
    await screen.findByText(/Waiting for the current job to finish/)
    await user.click(screen.getByRole("button", { name: "Hide" }))
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
    expect(getUpdaterSnapshot().state.status).toBe("waiting")
  })

  it("shows a bad signature plainly and lets you try again", async () => {
    const user = userEvent.setup()
    host$.downloadUpdate.mockRejectedValueOnce(
      "The update didn't pass its signature check, so it wasn't installed. Try again later."
    )
    await renderOffer()
    await user.click(
      screen.getByRole("button", { name: "Install and restart" })
    )
    expect(await screen.findByText("Update failed")).toBeTruthy()
    expect(screen.getByText(/didn't pass its signature check/)).toBeTruthy()
    expect(host$.installUpdate).not.toHaveBeenCalled()
    await expectNoAxeViolations()

    await user.click(screen.getByRole("button", { name: "Try again" }))
    await waitFor(() => expect(host$.installUpdate).toHaveBeenCalledTimes(1))
  })

  it("Later after a failure hides the dialog", async () => {
    const user = userEvent.setup()
    host$.installUpdate.mockRejectedValue("The update installer didn't start.")
    await renderOffer()
    await user.click(
      screen.getByRole("button", { name: "Install and restart" })
    )
    await screen.findByRole("button", { name: "Try again" })
    await user.click(screen.getByRole("button", { name: "Later" }))
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
  })
})
