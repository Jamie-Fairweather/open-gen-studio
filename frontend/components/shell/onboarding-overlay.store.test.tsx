/** @vitest-environment jsdom */
// OnboardingOverlay against the real studio store slices (only the host is mocked),
// so the overlay sees exactly what `requestBlueprintInstall` and the first-run flag
// really do — no store behaviour the app can't produce.
import type React from "react"
import { act, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { Blueprint, RuntimeInstall } from "@/lib/host"

const host = vi.hoisted(() => ({
  isTauri: vi.fn(() => true),
  listSettings: vi.fn<() => Promise<Record<string, string>>>(async () => ({})),
  setSetting: vi.fn<(key: string, value: string) => Promise<void>>(
    async () => {}
  ),
  ensureDownload: vi.fn<
    () => Promise<{
      status: "ready" | "queued"
      jobId: string | null
      message: null
    }>
  >(async () => ({ status: "queued", jobId: "bp-job", message: null })),
  listDownloads: vi.fn(async () => ({
    active: null,
    paused: [],
    queued: [],
    history: [],
  })),
  getSystemSpecs: vi.fn(async () => ({
    ramBytes: 32 * 1024 ** 3,
    vramBytes: 12 * 1024 ** 3,
    gpuName: "Test GPU",
  })),
  // Rejects so the overlay falls back to "no GPU info" (it catches to null).
  detectGpu: vi.fn(async () => {
    throw new Error("no gpu")
  }),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("@/hooks/use-media-query", () => ({
  useMediaQuery: () => false,
}))

vi.mock("@/components/shell/titlebar", () => ({
  Titlebar: ({ leading }: { leading?: React.ReactNode }) => (
    <div data-testid="titlebar">{leading}</div>
  ),
}))

vi.mock("@/components/shell/onboarding-install-progress", () => ({
  OnboardingInstallProgress: ({ error }: { error: string | null }) => (
    <div data-testid="install-progress">
      {error ? `error:${error}` : "progress"}
    </div>
  ),
}))

const store = vi.hoisted(() => ({
  current: null as ReturnType<
    typeof import("@/test/create-test-store").createTestStudioStore
  > | null,
}))

vi.mock("@/components/studio/store", async () => {
  const { createTestStudioStore } = await import("@/test/create-test-store")
  const useStore = createTestStudioStore()
  store.current = useStore
  return { useStudioStore: useStore }
})

import { notifyError } from "@/lib/notify"
import { OnboardingOverlay } from "./onboarding-overlay"

const DIALOG = { name: "Set up Open Gen Studio" }

function officialBlueprint(modelsReady: number): Blueprint {
  return {
    id: "krea2-turbo",
    name: "Krea 2 Turbo",
    category: "image",
    description: "Fast",
    arch: "krea2",
    runtime: "comfyui",
    source: "official",
    minimumVramGb: null,
    modelCount: 1,
    modelsReady,
    totalSizeBytes: null,
    localSizeBytes: 0,
    dir: "",
    thumbnailPath: null,
    requiresHfToken: false,
    requiresCivitaiToken: false,
  } as unknown as Blueprint
}

function readyComfy(): RuntimeInstall {
  return {
    id: "r1",
    engine: "comfyui",
    installState: "installed",
    status: "stopped",
    installPath: "C:/comfy",
    version: "v1",
    port: 8188,
    error: null,
    lastStartError: null,
    createdAt: 0,
    updatedAt: 0,
  } as unknown as RuntimeInstall
}

function s() {
  return store.current!
}

beforeEach(() => {
  vi.clearAllMocks()
  host.isTauri.mockReturnValue(true)
  // Resume on the install step with ComfyUI done: next is the Blueprint download.
  host.listSettings.mockResolvedValue({
    ui_onboarding_v1: JSON.stringify({
      step: "install",
      blueprintId: "krea2-turbo",
    }),
  })
  host.ensureDownload.mockResolvedValue({
    status: "queued",
    jobId: "bp-job",
    message: null,
  })
  s().setState({
    startupHydrated: true,
    blueprintsLoaded: true,
    blueprintsError: null,
    firstRunComplete: false,
    blueprints: [officialBlueprint(0)],
    runtimes: [readyComfy()],
    downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
    gpu: null,
  })
})

describe("OnboardingOverlay with the real store", () => {
  it("shows a Blueprint enqueue failure in the overlay with Retry", async () => {
    const user = userEvent.setup()
    host.ensureDownload.mockRejectedValueOnce(new Error("disk full"))
    render(<OnboardingOverlay />)

    await waitFor(() => {
      expect(screen.getByTestId("install-progress")).toHaveTextContent(
        "error:disk full"
      )
    })
    // Shown in the overlay, not as a toast hidden underneath it.
    expect(notifyError).not.toHaveBeenCalled()

    await user.click(screen.getByRole("button", { name: "Retry" }))
    await waitFor(() => {
      expect(host.ensureDownload).toHaveBeenCalledTimes(2)
    })
    await waitFor(() => {
      expect(screen.getByTestId("install-progress")).toHaveTextContent(
        "progress"
      )
    })
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull()
  })

  it("saves first_run_complete when done, and uninstalling later never brings it back", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      render(<OnboardingOverlay />)
      expect(await screen.findByRole("dialog", DIALOG)).toBeInTheDocument()
      await waitFor(() => {
        expect(host.ensureDownload).toHaveBeenCalledTimes(1)
      })

      // The download finished.
      act(() => {
        s()
          .getState()
          .setBlueprints([officialBlueprint(1)])
      })
      await waitFor(() => {
        expect(host.setSetting).toHaveBeenCalledWith("first_run_complete", "1")
      })
      expect(host.setSetting).toHaveBeenCalledWith("ui_onboarding_v1", "")
      expect(s().getState().firstRunComplete).toBe(true)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(500)
      })
      expect(screen.queryByRole("dialog", DIALOG)).toBeNull()

      // Uninstall the last Official Blueprint in the same session.
      act(() => {
        s()
          .getState()
          .setBlueprints([officialBlueprint(0)])
      })
      await act(async () => {
        await vi.advanceTimersByTimeAsync(500)
      })
      expect(screen.queryByRole("dialog", DIALOG)).toBeNull()
      expect(host.listSettings).toHaveBeenCalledTimes(1)
      expect(host.ensureDownload).toHaveBeenCalledTimes(1)
    } finally {
      vi.useRealTimers()
    }
  })
})
