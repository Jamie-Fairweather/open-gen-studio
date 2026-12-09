/** @vitest-environment jsdom */
// FirstRunOverlay against the real studio store slices (only the host is mocked),
// so the overlay sees exactly what `requestBlueprintInstall` and the first-run flag
// really do — no store behaviour the app can't produce.
import type React from "react"
import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { Blueprint, HfAccess, RuntimeInstall } from "@/lib/host"
import type { HostFns } from "@/test/mocks/host"

/** Hugging Face as the host sees it: whether a token is saved, and what it lets in. */
const hf = vi.hoisted(() => ({
  tokenSaved: false,
  access: "termsNotAccepted" as HfAccess,
}))

const host = vi.hoisted(() => ({
  providerTokenStatus: vi.fn(async () => ({
    huggingface: hf.tokenSaved,
    civitai: false,
    huggingfaceEnvVar: null,
    civitaiEnvVar: null,
    huggingfaceError: null,
    civitaiError: null,
  })),
  setProviderToken: vi.fn(async () => {
    hf.tokenSaved = true
    return "verified" as const
  }),
  checkHfAccess: vi.fn(async (urls: string[]) => urls.map(() => hf.access)),
  // Implementation set in beforeEach (needs fixtures, which load after hoisting).
  getBlueprint: vi.fn<HostFns["getBlueprint"]>(),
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

vi.mock("@/components/shell/first-run-install-progress", () => ({
  FirstRunInstallProgress: ({ error }: { error: string | null }) => (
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
import { makeBlueprintDetail } from "@/test/fixtures"
import { FirstRunOverlay } from "./first-run-overlay"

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
    ui_first_run_v1: JSON.stringify({
      step: "install",
      blueprintId: "krea2-turbo",
      startMode: "studio",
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

describe("FirstRunOverlay with the real store", () => {
  it("shows a Blueprint enqueue failure in the overlay with Retry", async () => {
    const user = userEvent.setup()
    host.ensureDownload.mockRejectedValueOnce(new Error("disk full"))
    render(<FirstRunOverlay />)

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
      render(<FirstRunOverlay />)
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
      expect(host.setSetting).toHaveBeenCalledWith("ui_first_run_v1", "")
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

describe("FirstRunOverlay account step with the real store", () => {
  const FLUX_REPO = "black-forest-labs/FLUX.3-image-klein"

  beforeEach(() => {
    hf.tokenSaved = false
    hf.access = "termsNotAccepted"
    // Fresh setup: nothing saved, so it asks how to start, then opens the Blueprint step.
    host.listSettings.mockResolvedValue({})
    host.getBlueprint.mockImplementation(async (id) =>
      makeBlueprintDetail({
        id,
        models: [
          {
            filename: "flux3.safetensors",
            path: "diffusion_models",
            ready: false,
            gated: false,
            url: "https://huggingface.co/Comfy-Org/flux3/resolve/main/flux3.safetensors",
            acceptance: {
              repo: FLUX_REPO,
              pageUrl: `https://huggingface.co/${FLUX_REPO}`,
              checkUrl: `https://huggingface.co/${FLUX_REPO}/resolve/main/LICENSE.md`,
            },
          },
        ],
      })
    )
    const base = officialBlueprint(0)
    s().setState({
      blueprints: [
        {
          ...base,
          id: "flux3-image-klein",
          name: "FLUX 3 Image Klein",
          requiresHfToken: true,
        },
        { ...base, id: "z-image-turbo", name: "Z-Image Turbo" },
      ],
    })
  })

  function blueprintDownloads() {
    return host.ensureDownload.mock.calls.length
  }

  /** Clicks Continue once it is enabled. */
  async function continueSetup(user: ReturnType<typeof userEvent.setup>) {
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Continue" })).toBeEnabled()
    })
    await user.click(screen.getByRole("button", { name: "Continue" }))
  }

  /** Starts in Studio (picked already) and continues to the Blueprint step. */
  async function passStartMode(user: ReturnType<typeof userEvent.setup>) {
    await screen.findByText("How do you want to start?")
    await continueSetup(user)
    await screen.findByText("Pick your first Blueprint")
  }

  it("asks for the token, then the licence, inside setup, and only then installs", async () => {
    const user = userEvent.setup()
    render(<FirstRunOverlay />)
    const cover = await screen.findByRole("dialog", DIALOG)
    await passStartMode(user)
    await continueSetup(user)

    // The token dialog opens on top of setup, inside its cover.
    const tokenDialog = await screen.findByRole("dialog", {
      name: "Hugging Face token required",
    })
    expect(cover).toContainElement(tokenDialog)
    await user.type(within(tokenDialog).getByLabelText("Access token"), "hf_x")
    await user.click(
      within(tokenDialog).getByRole("button", { name: "Save & download" })
    )

    // Then the licence: a link to the maker's page, and "I've accepted" re-checks.
    const terms = await screen.findByRole("dialog", {
      name: "Accept model terms",
    })
    expect(cover).toContainElement(terms)
    expect(
      within(terms).getByRole("button", { name: FLUX_REPO })
    ).toBeInTheDocument()
    expect(screen.getByText("Setup · Blueprint")).toBeInTheDocument()
    expect(blueprintDownloads()).toBe(0)

    hf.access = "granted"
    await user.click(
      within(terms).getByRole("button", { name: "I've accepted - continue" })
    )

    expect(await screen.findByText("Installing")).toBeInTheDocument()
    await waitFor(() => {
      expect(host.ensureDownload).toHaveBeenCalledWith({
        kind: "blueprint",
        id: "flux3-image-klein",
      })
    })
    // Queued once, by setup's Install step, not by the dialogs as well.
    expect(blueprintDownloads()).toBe(1)
  })

  it("goes back to the picks on Cancel, suggesting the pick that needs no account", async () => {
    const user = userEvent.setup()
    render(<FirstRunOverlay />)
    await screen.findByRole("dialog", DIALOG)
    await passStartMode(user)
    await continueSetup(user)
    const tokenDialog = await screen.findByRole("dialog", {
      name: "Hugging Face token required",
    })
    await user.click(
      within(tokenDialog).getByRole("button", { name: "Cancel" })
    )

    expect(
      await screen.findByText("No Hugging Face account?")
    ).toBeInTheDocument()
    expect(screen.getByText("Setup · Blueprint")).toBeInTheDocument()
    await waitFor(() => {
      expect(
        screen.queryByRole("dialog", { name: "Hugging Face token required" })
      ).toBeNull()
    })
    expect(s().getState().pendingInstall).toBeNull()

    await user.click(screen.getByRole("button", { name: "Use Z-Image Turbo" }))
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(await screen.findByText("Installing")).toBeInTheDocument()
    await waitFor(() => {
      expect(host.ensureDownload).toHaveBeenCalledWith({
        kind: "blueprint",
        id: "z-image-turbo",
      })
    })
    expect(host.ensureDownload).toHaveBeenCalledTimes(1)
  })
})
