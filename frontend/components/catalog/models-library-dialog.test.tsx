import { beforeEach, describe, expect, it, vi } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { act, render, screen, waitFor, within } from "@testing-library/react"
import { holdExitAnimations } from "@/test/exit-animations"
import userEvent from "@testing-library/user-event"
import type { LoraPack, UpscaleModelInfo } from "@/lib/host"
import type { HostFns } from "@/test/mocks/host"
import { makeLicense, makeLoraPack, makeUpscaler } from "@/test/fixtures"

const listLoras = vi.fn(async (): Promise<LoraPack[]> => [])
const listUpscalers = vi.fn(async (): Promise<UpscaleModelInfo[]> => [])
const listModelFiles = vi.fn<HostFns["listModelFiles"]>(async () => [])
const openModelsDir = vi.fn(async () => "/models")
const notifyError = vi.fn()
const unlistenLoras = vi.fn()
const unlistenUpscalers = vi.fn()
let lorasUpdated: ((id: string) => void) | null = null
let upscalersUpdated: ((id: string) => void) | null = null

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    listLoras: () => listLoras(),
    listUpscalers: () => listUpscalers(),
    listModelFiles: () => listModelFiles(),
    openModelsDir: () => openModelsDir(),
    onLorasUpdated: (h: (id: string) => void) => {
      lorasUpdated = h
      return Promise.resolve(unlistenLoras)
    },
    onUpscalersUpdated: (h: (id: string) => void) => {
      upscalersUpdated = h
      return Promise.resolve(unlistenUpscalers)
    },
  })
})

vi.mock("@/lib/notify", () => ({
  notifyError: (...a: Parameters<typeof notifyError>) => notifyError(...a),
}))

import { ModelsLibraryDialog } from "./models-library-dialog"

describe("ModelsLibraryDialog", () => {
  beforeEach(() => {
    listLoras.mockReset().mockResolvedValue([])
    listUpscalers.mockReset().mockResolvedValue([])
    listModelFiles.mockReset().mockResolvedValue([])
    openModelsDir.mockReset().mockResolvedValue("/models")
    notifyError.mockReset()
    unlistenLoras.mockReset()
    unlistenUpscalers.mockReset()
  })

  it("shows its views as tabs that say which one is open and follow the arrow keys", async () => {
    const user = userEvent.setup()
    render(<ModelsLibraryDialog open onOpenChange={() => {}} />)
    await waitFor(() =>
      expect(screen.getByText(/No LoRA packs yet/)).toBeTruthy()
    )
    const loras = screen.getByRole("tab", { name: "LoRAs" })
    const upscale = screen.getByRole("tab", { name: "Upscale" })
    expect(loras).toHaveAttribute("aria-selected", "true")
    expect(upscale).toHaveAttribute("aria-selected", "false")
    expect(screen.getByRole("tabpanel")).toHaveTextContent(/No LoRA packs/)

    await user.click(loras)
    await user.keyboard("{ArrowRight}")
    expect(upscale).toHaveFocus()
    await user.keyboard("{Enter}")
    expect(upscale).toHaveAttribute("aria-selected", "true")
    expect(loras).toHaveAttribute("aria-selected", "false")
    await waitFor(() =>
      expect(screen.getByRole("tabpanel")).toHaveTextContent(
        /No Official upscalers/
      )
    )
  })

  it("loads tabs, installs, progress, and open folder", async () => {
    const user = userEvent.setup()
    const onInstallLora = vi.fn()
    const onInstallUpscaler = vi.fn()
    listLoras.mockResolvedValue([
      {
        id: "p1",
        name: "Lora1",
        description: "",
        source: "mine",
        triggerWords: [],
        defaultStrength: 1,
        strengthMin: 0,
        strengthMax: 2,
        arches: ["flux"],
        variants: [
          {
            arch: "flux",
            filename: "f",
            path: "",
            url: "u",
            ready: false,
            triggerWords: [],
            license: null,
          },
          {
            arch: "bogus",
            filename: "b",
            path: "",
            url: "u",
            ready: false,
            triggerWords: [],
            license: null,
          },
        ],
        variantsReady: 0,
        variantCount: 2,
        helperFor: [],
      },
    ])
    listUpscalers.mockResolvedValue([
      {
        id: "u1",
        name: "4x Model",
        kind: "sr",
        scale: 4,
        filename: "u.pth",
        ready: false,
        description: "nice",
      } as UpscaleModelInfo,
      {
        id: "u2",
        name: "Supir",
        kind: "supir",
        scale: 1,
        filename: "s.pth",
        ready: true,
        description: "",
      } as UpscaleModelInfo,
    ])
    listModelFiles.mockResolvedValue([
      { relativePath: "a.safetensors", bytes: 1024 },
    ])

    render(
      <ModelsLibraryDialog
        open
        onOpenChange={() => {}}
        preferArch="flux"
        onInstallLora={onInstallLora}
        onInstallUpscaler={onInstallUpscaler}
      />
    )

    await waitFor(() => expect(screen.getByText("Lora1")).toBeTruthy())
    await user.click(screen.getByRole("button", { name: /^Flux.1$/i }))
    expect(onInstallLora).toHaveBeenCalledWith("p1", "flux")

    await user.click(screen.getByRole("button", { name: /^bogus$/i }))
    expect(onInstallLora).toHaveBeenCalledTimes(1)

    lorasUpdated?.("")

    await user.click(screen.getByRole("tab", { name: /^Upscale$/i }))
    await waitFor(() =>
      expect(screen.getByRole("button", { name: /^Install$/i })).toBeTruthy()
    )
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(onInstallUpscaler).toHaveBeenCalledWith("u1")
    upscalersUpdated?.("")

    await user.click(screen.getByRole("tab", { name: /^Files$/i }))
    await waitFor(() => expect(screen.getByText("a.safetensors")).toBeTruthy())
    await user.click(screen.getByRole("tab", { name: /^LoRAs$/i }))
    await waitFor(() => expect(screen.getByText("Lora1")).toBeTruthy())

    await user.click(screen.getByRole("button", { name: /Open folder/i }))
    expect(openModelsDir).toHaveBeenCalled()
    openModelsDir.mockRejectedValueOnce(new Error("nope"))
    await user.click(screen.getByRole("button", { name: /Open folder/i }))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("nope"),
      "Could not open folder"
    )
    openModelsDir.mockRejectedValueOnce("folder fail")
    await user.click(screen.getByRole("button", { name: /Open folder/i }))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("folder fail"),
      "Could not open folder"
    )
  })

  it("uninstalls an installed upscaler after asking, and reloads when it is gone", async () => {
    const user = userEvent.setup()
    const onUninstallUpscaler = vi.fn()
    const supir = {
      id: "supir-v0q",
      name: "SUPIR v0Q",
      kind: "supir",
      scale: 2,
      filename: "SUPIR-v0Q_fp16.safetensors",
      ready: true,
      description: "",
    } as UpscaleModelInfo
    const sr = {
      id: "4x-ultrasharp",
      name: "4x UltraSharp",
      kind: "sr",
      scale: 4,
      filename: "4x-UltraSharp.pth",
      ready: false,
      description: "",
    } as UpscaleModelInfo
    listUpscalers.mockResolvedValue([supir, sr])
    render(
      <ModelsLibraryDialog
        open
        onOpenChange={() => {}}
        onUninstallUpscaler={onUninstallUpscaler}
      />
    )
    await user.click(screen.getByRole("tab", { name: /^Upscale$/i }))
    // Only an installed model offers Uninstall; the other still offers Install.
    await user.click(
      await screen.findByRole("button", { name: "Uninstall SUPIR v0Q" })
    )
    expect(
      screen.queryByRole("button", { name: "Uninstall 4x UltraSharp" })
    ).toBeNull()
    const dialog = await screen.findByRole("alertdialog")
    expect(dialog).toHaveTextContent(
      /SDXL checkpoint it shares stays while something else needs it/
    )
    expect(onUninstallUpscaler).not.toHaveBeenCalled()
    await user.click(within(dialog).getByRole("button", { name: "Uninstall" }))
    expect(onUninstallUpscaler).toHaveBeenCalledWith("supir-v0q")

    // The host's `upscale://updated` reloads the list: it reads not installed.
    listUpscalers.mockResolvedValue([{ ...supir, ready: false }, sr])
    act(() => upscalersUpdated?.("supir-v0q"))
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "Uninstall SUPIR v0Q" })
      ).toBeNull()
    )
    expect(screen.getAllByRole("button", { name: /^Install$/i })).toHaveLength(
      2
    )
  })

  it("shows each upscaler's license, with the badge for a non-commercial one", async () => {
    const user = userEvent.setup()
    listUpscalers.mockResolvedValue([
      makeUpscaler({
        id: "4x-ultrasharp",
        name: "4x UltraSharp",
        ready: false,
        license: makeLicense({
          name: "CC BY-NC-SA 4.0",
          url: "https://creativecommons.org/licenses/by-nc-sa/4.0/",
          commercialUse: "no",
          terms: "Non-commercial use only.",
        }),
      }),
      makeUpscaler({ id: "4x-nomos8k-sc", name: "4x Nomos8k SC" }),
    ])
    render(<ModelsLibraryDialog open onOpenChange={() => {}} />)
    await user.click(screen.getByRole("tab", { name: /^Upscale$/i }))
    const ultrasharp = (await screen.findByText("4x UltraSharp")).closest("li")!
    expect(
      within(ultrasharp).getByRole("button", {
        name: "Open the CC BY-NC-SA 4.0 license",
      })
    ).toBeInTheDocument()
    expect(within(ultrasharp).getByText("Non-commercial")).toBeInTheDocument()
    const nomos = screen.getByText("4x Nomos8k SC").closest("li")!
    expect(
      within(nomos).getByRole("button", { name: "Open the Apache-2.0 license" })
    ).toBeInTheDocument()
    expect(within(nomos).queryByText("Non-commercial")).toBeNull()
  })

  it("shows user packs, ready variants, loading tabs, and list string errors", async () => {
    const user = userEvent.setup()
    let resolveLoras!: (v: LoraPack[]) => void
    listLoras.mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolveLoras = r
        })
    )
    let resolveUps!: (v: UpscaleModelInfo[]) => void
    listUpscalers.mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolveUps = r
        })
    )
    let resolveFiles!: (v: { relativePath: string; bytes: number }[]) => void
    listModelFiles.mockImplementationOnce(
      () =>
        new Promise((r) => {
          resolveFiles = r
        })
    )

    render(
      <ModelsLibraryDialog open onOpenChange={() => {}} preferArch="flux" />
    )
    expect(screen.getByText(/Loading…/)).toBeTruthy()

    resolveLoras([
      {
        id: "mine",
        name: "My Pack",
        description: "",
        source: "mine",
        triggerWords: [],
        defaultStrength: 1,
        strengthMin: 0,
        strengthMax: 2,
        arches: ["flux", "z-image"],
        variants: [
          {
            arch: "flux",
            filename: "f",
            path: "",
            url: "u",
            ready: true,
            triggerWords: [],
            license: null,
          },
          {
            arch: "z-image",
            filename: "z",
            path: "",
            url: "u",
            ready: false,
            triggerWords: [],
            license: null,
          },
        ],
        variantsReady: 1,
        variantCount: 2,
        helperFor: [],
      },
      // An Official helper lives in its Blueprint's LoRA panel, not in the library.
      makeLoraPack({
        id: "qwen-edit-lightning",
        name: "Lightning",
        source: "official",
        helperFor: ["qwen-image-edit-2511"],
      }),
    ])
    await waitFor(() => expect(screen.getByText("My Pack")).toBeTruthy())
    expect(screen.queryByText("Lightning")).toBeNull()
    // No origin pill: every listed pack is the user's own.
    expect(screen.queryByText(/Mine|Official/)).toBeNull()
    expect(screen.getByRole("button", { name: /Flux.1 ✓/i })).toBeDisabled()

    await user.click(screen.getByRole("tab", { name: /^Upscale$/i }))
    expect(screen.getAllByText(/Loading…/).length).toBeGreaterThan(0)
    resolveUps([
      {
        id: "u1",
        name: "Busy",
        kind: "sr",
        scale: 2,
        filename: "b.pth",
        ready: false,
        description: "desc",
      } as UpscaleModelInfo,
    ])
    await waitFor(() => expect(screen.getByText("desc")).toBeTruthy())
    await user.click(screen.getByRole("button", { name: /^Install$/i }))

    await user.click(screen.getByRole("tab", { name: /^Files$/i }))
    expect(screen.getAllByText(/Loading…/).length).toBeGreaterThan(0)
    resolveFiles([{ relativePath: "w.safetensors", bytes: 512 }])
    await waitFor(() => expect(screen.getByText("w.safetensors")).toBeTruthy())

    listLoras.mockRejectedValueOnce("loras str")
    listUpscalers.mockRejectedValueOnce(new Error("up err"))
    listModelFiles.mockRejectedValueOnce("files str")
    lorasUpdated?.("")
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("loras str"),
        "Couldn't load LoRAs"
      )
    )
  })

  it("handles empty/error load states and closed dialog", async () => {
    listLoras.mockRejectedValueOnce(new Error("L fail"))
    listUpscalers.mockRejectedValueOnce("U fail")
    listModelFiles.mockRejectedValueOnce(new Error("F fail"))
    const { rerender } = render(
      <ModelsLibraryDialog open onOpenChange={() => {}} />
    )
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("F fail"),
        "Couldn't load model files"
      )
    )
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("U fail"),
      "Couldn't load upscalers"
    )
    await waitFor(() =>
      expect(screen.getByText(/No LoRA packs yet/)).toBeTruthy()
    )

    const user = userEvent.setup()
    listUpscalers.mockResolvedValue([])
    listModelFiles.mockResolvedValue([])
    await user.click(screen.getByRole("tab", { name: /^Upscale$/i }))
    await waitFor(() =>
      expect(screen.getByText(/No Official upscalers/)).toBeTruthy()
    )
    await user.click(screen.getByRole("tab", { name: /^Files$/i }))
    await waitFor(() =>
      expect(screen.getByText(/No model files yet/)).toBeTruthy()
    )

    rerender(<ModelsLibraryDialog open={false} onOpenChange={() => {}} />)
    expect(screen.queryByText("Models library")).toBeNull()
    // Closing drops both listeners.
    await waitFor(() => expect(unlistenLoras).toHaveBeenCalledTimes(1))
    expect(unlistenUpscalers).toHaveBeenCalledTimes(1)
  })

  it("takes busy state from the download queue, so a click that never queues can't stick (INSTALL-14)", async () => {
    const user = userEvent.setup()
    const onInstallLora = vi.fn()
    const onInstallUpscaler = vi.fn()
    listLoras.mockResolvedValue([
      {
        id: "p1",
        name: "Lora1",
        description: "",
        source: "mine",
        triggerWords: [],
        defaultStrength: 1,
        strengthMin: 0,
        strengthMax: 2,
        arches: ["flux"],
        variants: [
          {
            arch: "flux",
            filename: "f",
            path: "",
            url: "https://civitai.com/api/download/models/1",
            ready: false,
            triggerWords: [],
            license: null,
          },
        ],
        variantsReady: 0,
        variantCount: 1,
        helperFor: [],
      },
    ])
    listUpscalers.mockResolvedValue([
      {
        id: "u1",
        name: "4x Model",
        kind: "sr",
        scale: 4,
        filename: "u.pth",
        ready: false,
        description: "",
      } as UpscaleModelInfo,
    ])
    const library = (busy: { lora?: string[]; upscale?: string[] }) => (
      <ModelsLibraryDialog
        open
        onOpenChange={() => {}}
        onInstallLora={onInstallLora}
        onInstallUpscaler={onInstallUpscaler}
        loraBusyKeys={busy.lora}
        upscaleBusyIds={busy.upscale}
      />
    )
    const { rerender } = render(library({}))
    await waitFor(() => expect(screen.getByText("Lora1")).toBeTruthy())

    // The install stops at a CivitAI key prompt (then cancelled): nothing is queued,
    // so the button is ready for another try.
    await user.click(screen.getByRole("button", { name: /^Flux.1$/i }))
    expect(onInstallLora).toHaveBeenCalledWith("p1", "flux")
    expect(screen.getByRole("button", { name: /^Flux.1$/i })).toBeEnabled()

    // Queued: busy. Done or cancelled in Downloads: ready again.
    rerender(library({ lora: ["p1:flux"] }))
    expect(screen.getByRole("button", { name: /^Flux.1…$/i })).toBeDisabled()
    rerender(library({ lora: [] }))
    expect(screen.getByRole("button", { name: /^Flux.1$/i })).toBeEnabled()

    await user.click(screen.getByRole("tab", { name: /^Upscale$/i }))
    await waitFor(() =>
      expect(screen.getByRole("button", { name: /^Install$/i })).toBeEnabled()
    )
    rerender(library({ upscale: ["u1"] }))
    expect(screen.getByRole("button", { name: "…" })).toBeDisabled()
    rerender(library({ upscale: [] }))
    expect(screen.getByRole("button", { name: /^Install$/i })).toBeEnabled()
  })

  it("keeps its lists on screen through the close animation", async () => {
    const animations = holdExitAnimations()
    try {
      const { rerender } = render(
        <ModelsLibraryDialog open onOpenChange={() => {}} />
      )
      await waitFor(() =>
        expect(screen.getByText(/No LoRA packs yet/)).toBeTruthy()
      )
      rerender(<ModelsLibraryDialog open={false} onOpenChange={() => {}} />)
      // Mid-fade the popup still shows what it showed, instead of an empty box.
      expect(screen.getByText("Models library")).toBeInTheDocument()
      expect(screen.getByText(/No LoRA packs yet/)).toBeInTheDocument()

      await act(() => animations.finish())
      await waitFor(() =>
        expect(screen.queryByText("Models library")).not.toBeInTheDocument()
      )
    } finally {
      animations.restore()
    }
  })
})
