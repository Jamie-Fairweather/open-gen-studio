import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import type { AvailableUpdate, UpdateProgress } from "@/lib/host"

const host = vi.hoisted(() => ({
  progress: null as ((p: UpdateProgress) => void) | null,
}))
const notify = vi.hoisted(() => vi.fn())
const notifyDismiss = vi.hoisted(() => vi.fn())

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    onUpdateProgress: vi.fn(async (handler: (p: UpdateProgress) => void) => {
      host.progress = handler
      return () => {
        host.progress = null
      }
    }),
  })
})
vi.mock("@/lib/notify", () => ({ notify, notifyDismiss }))

import * as hostModule from "@/lib/host"
import {
  BUSY_POLL_MS,
  LAUNCH_CHECK_DELAY_MS,
  UPDATE_TOAST_ID,
  cancelUpdateWait,
  checkForUpdates,
  closeUpdateDialog,
  getUpdaterSnapshot,
  installAfterCurrentWork,
  openUpdateDialog,
  resetUpdater,
  scheduleLaunchUpdateCheck,
  skipUpdate,
  startUpdateInstall,
  subscribeUpdater,
  updateChannel,
} from "./updater"

const host$ = vi.mocked(hostModule)

const UPDATE: AvailableUpdate = {
  version: "0.3.0",
  currentVersion: "0.2.2",
  notes: "## Fixed\n\n- Things.",
}

function status() {
  return getUpdaterSnapshot().state.status
}

/** A direct-download install with `UPDATE` on the feed. */
function directWithUpdate() {
  host$.getUpdateChannel.mockResolvedValue("direct")
  host$.checkForUpdate.mockResolvedValue(UPDATE)
}

beforeEach(() => {
  vi.clearAllMocks()
  resetUpdater()
  host$.getUpdateChannel.mockResolvedValue("dev")
  host$.checkForUpdate.mockResolvedValue(null)
  host$.getUpdateBlocker.mockResolvedValue("none")
  host$.downloadUpdate.mockResolvedValue(undefined)
  host$.installUpdate.mockResolvedValue(undefined)
  host$.listSettings.mockResolvedValue({})
  host$.setSetting.mockResolvedValue(undefined)
})

afterEach(() => {
  vi.useRealTimers()
})

describe("which builds check", () => {
  it.each(["dev", "store", "prerelease"] as const)(
    "a %s build never asks the feed, launch or manual",
    async (channel) => {
      host$.getUpdateChannel.mockResolvedValue(channel)
      await checkForUpdates({ manual: false })
      await checkForUpdates({ manual: true })
      expect(host$.checkForUpdate).not.toHaveBeenCalled()
      expect(status()).toBe("idle")
    }
  )

  it("asks the host for the channel once per launch", async () => {
    host$.getUpdateChannel.mockResolvedValue("direct")
    await updateChannel()
    await checkForUpdates({ manual: true })
    expect(host$.getUpdateChannel).toHaveBeenCalledTimes(1)
    expect(getUpdaterSnapshot().channel).toBe("direct")
  })

  it("treats a host that can't say as a dev build", async () => {
    host$.getUpdateChannel.mockRejectedValue(new Error("ipc"))
    expect(await updateChannel()).toBe("dev")
    await checkForUpdates({ manual: true })
    expect(host$.checkForUpdate).not.toHaveBeenCalled()
  })

  it("runs the launch check once startup has settled, and can be cancelled", async () => {
    vi.useFakeTimers()
    directWithUpdate()
    const stop = scheduleLaunchUpdateCheck()
    await vi.advanceTimersByTimeAsync(LAUNCH_CHECK_DELAY_MS - 1)
    expect(host$.checkForUpdate).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1)
    expect(host$.checkForUpdate).toHaveBeenCalledTimes(1)
    stop()

    resetUpdater()
    scheduleLaunchUpdateCheck()()
    await vi.advanceTimersByTimeAsync(LAUNCH_CHECK_DELAY_MS)
    expect(host$.checkForUpdate).toHaveBeenCalledTimes(1)
  })
})

describe("checking", () => {
  it("launch check: offers a new version in a toast that opens the dialog", async () => {
    directWithUpdate()
    await checkForUpdates({ manual: false })
    expect(getUpdaterSnapshot().state).toEqual({
      status: "available",
      update: UPDATE,
    })
    expect(getUpdaterSnapshot().dialogOpen).toBe(false)
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({
        id: UPDATE_TOAST_ID,
        title: "Version 0.3.0 is available",
        timeout: 0,
      })
    )
    notify.mock.calls[0]![0].action.onClick()
    expect(getUpdaterSnapshot().dialogOpen).toBe(true)
    expect(notifyDismiss).toHaveBeenCalledWith(UPDATE_TOAST_ID)
  })

  it("launch check: stays quiet about a skipped version", async () => {
    directWithUpdate()
    host$.listSettings.mockResolvedValue({ update_skipped_version: "0.3.0" })
    await checkForUpdates({ manual: false })
    expect(notify).not.toHaveBeenCalled()
    // Settings → About still shows it.
    expect(status()).toBe("available")
  })

  it("launch check: a skipped older version doesn't hide a newer one", async () => {
    directWithUpdate()
    host$.listSettings.mockResolvedValue({ update_skipped_version: "0.2.9" })
    await checkForUpdates({ manual: false })
    expect(notify).toHaveBeenCalledTimes(1)
  })

  it("launch check: still offers it when the skipped version can't be read", async () => {
    directWithUpdate()
    host$.listSettings.mockRejectedValue(new Error("db"))
    await checkForUpdates({ manual: false })
    expect(notify).toHaveBeenCalledTimes(1)
  })

  it("launch check: a failure (offline) is silent and changes nothing", async () => {
    host$.getUpdateChannel.mockResolvedValue("direct")
    host$.checkForUpdate.mockRejectedValue(
      "The update server couldn't be reached."
    )
    await checkForUpdates({ manual: false })
    expect(status()).toBe("idle")
    expect(notify).not.toHaveBeenCalled()
  })

  it("launch check: up to date leaves nothing to show", async () => {
    host$.getUpdateChannel.mockResolvedValue("direct")
    await checkForUpdates({ manual: false })
    expect(status()).toBe("idle")
  })

  it("manual check: says when this is the newest version", async () => {
    host$.getUpdateChannel.mockResolvedValue("direct")
    const seen: string[] = []
    // Each status once (learning the channel notifies too, with the state unchanged).
    const stop = subscribeUpdater(() => {
      if (seen.at(-1) !== status()) seen.push(status())
    })
    await checkForUpdates({ manual: true })
    stop()
    expect(seen).toEqual(["idle", "checking", "upToDate"])
  })

  it("manual check: opens the dialog, even for a skipped version", async () => {
    directWithUpdate()
    host$.listSettings.mockResolvedValue({ update_skipped_version: "0.3.0" })
    await checkForUpdates({ manual: true })
    expect(getUpdaterSnapshot().dialogOpen).toBe(true)
    expect(notify).not.toHaveBeenCalled()
  })

  it("manual check: keeps the failure to show in place", async () => {
    host$.getUpdateChannel.mockResolvedValue("direct")
    host$.checkForUpdate.mockRejectedValue(
      "The update server couldn't be reached."
    )
    await checkForUpdates({ manual: true })
    expect(getUpdaterSnapshot().state).toEqual({
      status: "error",
      error: "The update server couldn't be reached.",
      update: null,
    })
  })

  it("doesn't start a check while an update is downloading", async () => {
    directWithUpdate()
    await checkForUpdates({ manual: true })
    host$.downloadUpdate.mockReturnValue(new Promise(() => {}))
    // Never settles: the download hangs on purpose.
    startUpdateInstall(async () => {}).catch(() => {})
    await vi.waitFor(() => expect(status()).toBe("downloading"))
    await checkForUpdates({ manual: true })
    expect(host$.checkForUpdate).toHaveBeenCalledTimes(1)
  })
})

describe("installing", () => {
  beforeEach(async () => {
    directWithUpdate()
    await checkForUpdates({ manual: true })
  })

  it("downloads with progress, writes the session, then installs", async () => {
    const order: string[] = []
    let finishDownload!: () => void
    host$.downloadUpdate.mockImplementation(() => {
      order.push("download")
      return new Promise<void>((resolve) => {
        finishDownload = resolve
      })
    })
    host$.installUpdate.mockImplementation(async () => {
      order.push("install")
    })
    const flush = vi.fn(async () => {
      order.push("flush")
    })

    const done = startUpdateInstall(flush)
    await vi.waitFor(() => expect(host$.downloadUpdate).toHaveBeenCalled())
    host.progress!({ downloaded: 512, total: 2048 })
    expect(getUpdaterSnapshot().state).toEqual({
      status: "downloading",
      update: UPDATE,
      downloaded: 512,
      total: 2048,
    })
    const lateProgress = host.progress!
    finishDownload()
    await done
    expect(order).toEqual(["download", "flush", "install"])
    expect(status()).toBe("installing")
    // The progress listener is gone once the download is over, and a late tick is ignored.
    expect(host.progress).toBeNull()
    lateProgress({ downloaded: 2048, total: 2048 })
    expect(status()).toBe("installing")
  })

  it("still installs when progress can't be listened to", async () => {
    host$.onUpdateProgress.mockRejectedValueOnce(new Error("ipc"))
    await startUpdateInstall(async () => {})
    expect(host$.installUpdate).toHaveBeenCalledTimes(1)
  })

  it("asks first while a GPU job runs, and installs nothing yet", async () => {
    host$.getUpdateBlocker.mockResolvedValue("gpuJob")
    await startUpdateInstall(async () => {})
    expect(getUpdaterSnapshot().state).toEqual({
      status: "askWait",
      update: UPDATE,
      busy: "gpuJob",
    })
    expect(host$.downloadUpdate).not.toHaveBeenCalled()
  })

  it("Install after the job: waits for it to finish, then installs", async () => {
    vi.useFakeTimers()
    host$.getUpdateBlocker
      .mockResolvedValueOnce("download")
      .mockResolvedValueOnce("download")
      .mockResolvedValue("none")
    const flush = vi.fn(async () => {})
    const done = installAfterCurrentWork(flush)
    await vi.advanceTimersByTimeAsync(0)
    expect(getUpdaterSnapshot().state).toEqual({
      status: "waiting",
      update: UPDATE,
      busy: "download",
    })
    await vi.advanceTimersByTimeAsync(BUSY_POLL_MS)
    expect(host$.downloadUpdate).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(BUSY_POLL_MS)
    await done
    expect(host$.downloadUpdate).toHaveBeenCalledTimes(1)
    expect(flush).toHaveBeenCalledTimes(1)
    expect(host$.installUpdate).toHaveBeenCalledTimes(1)
  })

  it("waits again when a job started while the update downloaded", async () => {
    vi.useFakeTimers()
    host$.getUpdateBlocker
      .mockResolvedValueOnce("none")
      .mockResolvedValueOnce("gpuJob")
      .mockResolvedValue("none")
    const done = startUpdateInstall(async () => {})
    await vi.advanceTimersByTimeAsync(0)
    expect(status()).toBe("waiting")
    expect(host$.installUpdate).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(BUSY_POLL_MS)
    await done
    expect(host$.installUpdate).toHaveBeenCalledTimes(1)
  })

  it("Not now / Don't wait: drops the wait and goes back to the offer", async () => {
    vi.useFakeTimers()
    host$.getUpdateBlocker.mockResolvedValue("gpuJob")
    const done = installAfterCurrentWork(async () => {})
    await vi.advanceTimersByTimeAsync(0)
    expect(status()).toBe("waiting")
    cancelUpdateWait()
    expect(status()).toBe("available")
    host$.getUpdateBlocker.mockResolvedValue("none")
    await vi.advanceTimersByTimeAsync(BUSY_POLL_MS)
    await done
    expect(host$.downloadUpdate).not.toHaveBeenCalled()
    expect(status()).toBe("available")
  })

  it("a failed download (or bad signature) shows the error and installs nothing", async () => {
    const message =
      "The update didn't pass its signature check, so it wasn't installed. Try again later."
    host$.downloadUpdate.mockRejectedValue(message)
    const flush = vi.fn(async () => {})
    await startUpdateInstall(flush)
    expect(getUpdaterSnapshot().state).toEqual({
      status: "error",
      error: message,
      update: UPDATE,
    })
    expect(flush).not.toHaveBeenCalled()
    expect(host$.installUpdate).not.toHaveBeenCalled()

    // Try again starts over from the same update.
    host$.downloadUpdate.mockResolvedValue(undefined)
    await startUpdateInstall(flush)
    expect(host$.installUpdate).toHaveBeenCalledTimes(1)
  })

  it("an installer that won't start shows the error", async () => {
    host$.installUpdate.mockRejectedValue("The update installer didn't start.")
    await startUpdateInstall(async () => {})
    expect(status()).toBe("error")
  })

  it("a host error while asking what runs shows in place", async () => {
    host$.getUpdateBlocker.mockRejectedValue(new Error("ipc"))
    await startUpdateInstall(async () => {})
    expect(status()).toBe("error")
    host$.getUpdateBlocker.mockRejectedValue(new Error("ipc"))
    await installAfterCurrentWork(async () => {})
    expect(status()).toBe("error")
  })
})

describe("the dialog and Skip this version", () => {
  it("opens and closes without touching the offer", async () => {
    directWithUpdate()
    await checkForUpdates({ manual: false })
    openUpdateDialog()
    expect(getUpdaterSnapshot().dialogOpen).toBe(true)
    closeUpdateDialog()
    expect(getUpdaterSnapshot()).toEqual({
      state: { status: "available", update: UPDATE },
      dialogOpen: false,
      channel: "direct",
    })
  })

  it("remembers the skipped version and closes", async () => {
    directWithUpdate()
    await checkForUpdates({ manual: true })
    await skipUpdate()
    expect(host$.setSetting).toHaveBeenCalledWith(
      "update_skipped_version",
      "0.3.0"
    )
    expect(getUpdaterSnapshot()).toEqual({
      state: { status: "idle" },
      dialogOpen: false,
      channel: "direct",
    })
  })

  it("does nothing without an update", async () => {
    await skipUpdate()
    await startUpdateInstall(async () => {})
    await installAfterCurrentWork(async () => {})
    cancelUpdateWait()
    expect(host$.setSetting).not.toHaveBeenCalled()
    expect(host$.getUpdateBlocker).not.toHaveBeenCalled()
    expect(status()).toBe("idle")
  })
})
