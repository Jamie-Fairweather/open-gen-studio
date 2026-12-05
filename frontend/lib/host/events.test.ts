import { beforeEach, describe, expect, it, vi } from "vitest"

const listen = vi.hoisted(() =>
  vi.fn(async (_event: string, handler: (e: { payload: unknown }) => void) => {
    handler({ payload: "payload" })
    return () => {}
  })
)

vi.mock("@tauri-apps/api/event", () => ({ listen }))

import {
  onBlueprintProbe,
  onBlueprintSizes,
  onBlueprintsUpdated,
  onCatalogProgress,
  onDownloadManager,
  onDownloadProgress,
  onGalleryAdded,
  onGalleryDeleted,
  onGalleryUpdated,
  onJobHistory,
  onJobProgress,
  onJobQueue,
  onJobsUpdated,
  onLorasUpdated,
  onRuntimeProgress,
  onRuntimesUpdated,
  onUpscalersUpdated,
  onCustomNodesUpdated,
  onDataDirProgress,
  onDataDirCloseBlocked,
  onUpdateProgress,
} from "./events"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("host event listeners", () => {
  it("subscribes and forwards payloads for every channel", async () => {
    const cases: Array<{
      // `never` accepts every channel's handler type; the test feeds a spy.
      fn: (h: never) => Promise<() => void>
      event: string
      withPayload: boolean
    }> = [
      { fn: onGalleryDeleted, event: "gallery://deleted", withPayload: true },
      { fn: onJobsUpdated, event: "jobs://updated", withPayload: true },
      { fn: onGalleryAdded, event: "gallery://added", withPayload: true },
      { fn: onGalleryUpdated, event: "gallery://updated", withPayload: true },
      {
        fn: onDownloadProgress,
        event: "downloads://progress",
        withPayload: true,
      },
      {
        fn: onDownloadManager,
        event: "downloads://manager",
        withPayload: true,
      },
      { fn: onLorasUpdated, event: "loras://updated", withPayload: true },
      {
        fn: onUpscalersUpdated,
        event: "upscale://updated",
        withPayload: true,
      },
      {
        fn: onCustomNodesUpdated,
        event: "custom-nodes://updated",
        withPayload: true,
      },
      {
        fn: onCatalogProgress,
        event: "catalog://progress",
        withPayload: true,
      },
      { fn: onJobProgress, event: "jobs://progress", withPayload: true },
      { fn: onJobQueue, event: "jobs://queue", withPayload: true },
      { fn: onJobHistory, event: "jobs://history", withPayload: false },
      {
        fn: onBlueprintsUpdated,
        event: "blueprints://updated",
        withPayload: true,
      },
      {
        fn: onBlueprintSizes,
        event: "blueprints://sizes",
        withPayload: true,
      },
      {
        fn: onBlueprintProbe,
        event: "blueprints://probe",
        withPayload: true,
      },
      {
        fn: onRuntimesUpdated,
        event: "runtimes://updated",
        withPayload: true,
      },
      {
        fn: onRuntimeProgress,
        event: "runtimes://progress",
        withPayload: true,
      },
      {
        fn: onDataDirProgress,
        event: "data-dir://progress",
        withPayload: true,
      },
      {
        fn: onDataDirCloseBlocked,
        event: "data-dir://close-blocked",
        withPayload: true,
      },
      {
        fn: onUpdateProgress,
        event: "updater://progress",
        withPayload: true,
      },
    ]

    for (const { fn, event, withPayload } of cases) {
      const handler = vi.fn()
      await fn(handler as never)
      expect(listen).toHaveBeenCalledWith(event, expect.any(Function))
      if (withPayload) {
        expect(handler).toHaveBeenCalledWith("payload")
      } else {
        expect(handler).toHaveBeenCalledWith()
      }
    }
  })
})
