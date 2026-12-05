/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

vi.mock("./refine-derived", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./refine-derived")>()),
  deriveRefineState: (args: { modelId: string; usduEnabled: boolean }) => ({
    selected: {
      id: args.modelId || "m1",
      name: args.modelId === "supir" ? "SUPIR" : "4x Nomos",
      kind: args.modelId === "supir" ? "supir" : "sr",
      ready: args.modelId !== "need",
      description: "desc",
      scale: 4,
    },
    modelInstalling: false,
    modelQueued: false,
    modelBusy: false,
    usduInstalling: false,
    usduQueued: !args.usduEnabled,
    usduBusy: false,
    outW: 1024,
    outH: 1024,
    restorer: args.modelId === "supir" ? ("SUPIR" as const) : null,
    effectiveScale: 4,
    turboArch: true,
  }),
}))

import { RefineControls } from "./refine-controls"
import { RefineUsduControls } from "./refine-usdu-controls"
import { RefineModelSelect } from "./refine-model-select"
import { makeUpscaler } from "@/test/fixtures"

const models = [
  makeUpscaler({
    id: "m1",
    name: "4x Nomos",
    kind: "sr" as const,
    ready: true,
    description: "d",
    scale: 4,
  }),
  makeUpscaler({
    id: "need",
    name: "Need",
    kind: "sr" as const,
    ready: false,
    description: "",
    scale: 2,
  }),
  makeUpscaler({
    id: "supir",
    name: "SUPIR",
    kind: "supir" as const,
    ready: true,
    description: "s",
    scale: 2,
  }),
]

describe("refine ui", () => {
  it("controls enabled/disabled and usdu/supir", async () => {
    const onEnabledChange = vi.fn()
    const { rerender } = render(
      <RefineControls
        enabled={false}
        onEnabledChange={onEnabledChange}
        modelId="m1"
        onModelIdChange={vi.fn()}
        usduEnabled={false}
        onUsduEnabledChange={vi.fn()}
        usduScale={2}
        onUsduScaleChange={vi.fn()}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        models={models}
        usduReady={false}
        installingId={null}
        queuedIds={[]}
        pendingIds={[]}
        onInstallModel={vi.fn()}
        onEnsureUsdu={vi.fn()}
        width={512}
        height={512}
      />
    )
    expect(screen.getByText(/Make the image bigger/i)).toBeInTheDocument()

    rerender(
      <RefineControls
        enabled
        onEnabledChange={onEnabledChange}
        modelId="m1"
        onModelIdChange={vi.fn()}
        usduEnabled={false}
        onUsduEnabledChange={vi.fn()}
        usduScale={2}
        onUsduScaleChange={vi.fn()}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        models={models}
        usduReady
        installingId={null}
        queuedIds={[]}
        pendingIds={[]}
        onInstallModel={vi.fn()}
        onEnsureUsdu={vi.fn()}
        width={512}
        height={512}
      />
    )
    expect(screen.getByText(/Ultimate SD Upscale/i)).toBeInTheDocument()

    rerender(
      <RefineControls
        enabled
        onEnabledChange={onEnabledChange}
        modelId="supir"
        onModelIdChange={vi.fn()}
        usduEnabled={false}
        onUsduEnabledChange={vi.fn()}
        usduScale={2}
        onUsduScaleChange={vi.fn()}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        models={models}
        usduReady
        installingId={null}
        queuedIds={[]}
        pendingIds={[]}
        onInstallModel={vi.fn()}
        onEnsureUsdu={vi.fn()}
        width={512}
        height={512}
      />
    )
    expect(screen.getByText(/SUPIR downloads/i)).toBeInTheDocument()
  })

  it("usdu controls status, steps and denoise", async () => {
    const onUsduEnabledChange = vi.fn()
    const onEnsureUsdu = vi.fn()
    const onUsduScaleChange = vi.fn()
    const { rerender } = render(
      <RefineUsduControls
        usduEnabled={false}
        onUsduEnabledChange={onUsduEnabledChange}
        usduScale={2}
        onUsduScaleChange={onUsduScaleChange}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        usduReady={false}
        usduInstalling
        usduQueued={false}
        usduBusy={false}
        turboArch
        onEnsureUsdu={onEnsureUsdu}
      />
    )
    expect(screen.getByText(/Downloading/i)).toBeInTheDocument()

    rerender(
      <RefineUsduControls
        usduEnabled={false}
        onUsduEnabledChange={onUsduEnabledChange}
        usduScale={2}
        onUsduScaleChange={onUsduScaleChange}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        usduReady={false}
        usduInstalling={false}
        usduQueued
        usduBusy={false}
        turboArch={false}
        onEnsureUsdu={onEnsureUsdu}
      />
    )
    expect(screen.getByText(/Queued/i)).toBeInTheDocument()

    rerender(
      <RefineUsduControls
        usduEnabled
        onUsduEnabledChange={onUsduEnabledChange}
        usduScale={2}
        onUsduScaleChange={onUsduScaleChange}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        usduReady={false}
        usduInstalling={false}
        usduQueued={false}
        usduBusy={false}
        turboArch={false}
        onEnsureUsdu={onEnsureUsdu}
      />
    )
    expect(screen.getByText(/Not installed yet/i)).toBeInTheDocument()
    expect(screen.getByText("Steps")).toBeInTheDocument()

    const user = userEvent.setup()
    rerender(
      <RefineUsduControls
        usduEnabled={false}
        onUsduEnabledChange={onUsduEnabledChange}
        usduScale={4}
        onUsduScaleChange={onUsduScaleChange}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        usduReady={false}
        usduInstalling={false}
        usduQueued={false}
        usduBusy={false}
        turboArch={false}
        onEnsureUsdu={onEnsureUsdu}
      />
    )
    await user.click(
      screen.getByRole("switch", { name: /Ultimate SD Upscale/i })
    )
    expect(onUsduEnabledChange).toHaveBeenCalled()
    expect(onEnsureUsdu).toHaveBeenCalled()

    rerender(
      <RefineUsduControls
        usduEnabled
        onUsduEnabledChange={onUsduEnabledChange}
        usduScale={4}
        onUsduScaleChange={onUsduScaleChange}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        usduReady
        usduInstalling={false}
        usduQueued={false}
        usduBusy={false}
        turboArch={false}
        onEnsureUsdu={onEnsureUsdu}
      />
    )
    expect(screen.getByText("Steps")).toBeInTheDocument()
    expect(screen.getByText("Denoise")).toBeInTheDocument()
    await user.click(screen.getByRole("combobox", { name: /Scale/i }))
    // Base UI opens a Select on the animation frame after mousedown, so the
    // list may not be there yet when the click resolves: wait for it.
    await user.click(await screen.findByRole("option", { name: /2×/i }))
    expect(onUsduScaleChange).toHaveBeenCalledWith(2)
  })

  it("usdu scale fallback uses default item", () => {
    render(
      <RefineUsduControls
        usduEnabled
        onUsduEnabledChange={vi.fn()}
        usduScale={3 as unknown as 2}
        onUsduScaleChange={vi.fn()}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        usduReady
        usduInstalling={false}
        usduQueued={false}
        usduBusy={false}
        turboArch={false}
        onEnsureUsdu={vi.fn()}
      />
    )
    expect(screen.getByText("Scale")).toBeInTheDocument()
  })

  it("model select status labels and output", async () => {
    const onModelIdChange = vi.fn()
    const onInstallModel = vi.fn()
    const nomosModels = [
      makeUpscaler({
        id: "nomos",
        name: "4x Nomos Sharp",
        kind: "sr" as const,
        ready: false,
        description: "d",
        scale: 4,
      }),
      makeUpscaler({
        id: "queued",
        name: "Queued model",
        kind: "sr" as const,
        ready: false,
        description: "",
        scale: 2,
      }),
      ...models,
    ]
    render(
      <RefineModelSelect
        models={nomosModels}
        selected={nomosModels[0]}
        installingId={null}
        queuedIds={["queued"]}
        pendingIds={["nomos", "queued"]}
        modelInstalling={false}
        modelQueued={false}
        modelBusy={false}
        onModelIdChange={onModelIdChange}
        onInstallModel={onInstallModel}
        width={512}
        height={512}
        outW={2048}
        outH={2048}
        restorer={null}
        usduEnabled
        effectiveScale={4}
      />
    )
    expect(
      screen.getByLabelText(/Download 4x Nomos Sharp/i)
    ).toBeInTheDocument()

    render(
      <RefineModelSelect
        models={models}
        selected={models[1]}
        installingId="need"
        queuedIds={["supir"]}
        pendingIds={["need"]}
        modelInstalling
        modelQueued={false}
        modelBusy={false}
        onModelIdChange={onModelIdChange}
        onInstallModel={onInstallModel}
        width={512}
        height={512}
        outW={2048}
        outH={2048}
        restorer={null}
        usduEnabled
        effectiveScale={4}
      />
    )
    expect(screen.getAllByText(/Ultimate SD Upscale 4/).length).toBeGreaterThan(
      0
    )

    render(
      <RefineModelSelect
        models={models}
        selected={models[2]}
        installingId={null}
        queuedIds={[]}
        pendingIds={[]}
        modelInstalling={false}
        modelQueued={false}
        modelBusy={false}
        onModelIdChange={onModelIdChange}
        onInstallModel={onInstallModel}
        width={512}
        height={512}
        outW={1024}
        outH={1024}
        restorer="SUPIR"
        usduEnabled={false}
        effectiveScale={2}
      />
    )
    expect(screen.getByText(/SUPIR 2/)).toBeInTheDocument()

    render(
      <RefineModelSelect
        models={[]}
        selected={undefined}
        installingId={null}
        queuedIds={[]}
        pendingIds={[]}
        modelInstalling={false}
        modelQueued={false}
        modelBusy={false}
        onModelIdChange={onModelIdChange}
        onInstallModel={onInstallModel}
        outW={null}
        outH={null}
        restorer={null}
        usduEnabled={false}
        effectiveScale={4}
      />
    )
  })

  it("select captions name their trigger and never press a button", async () => {
    const onInstallModel = vi.fn()
    render(
      <RefineModelSelect
        models={models}
        selected={models[1]}
        installingId={null}
        queuedIds={[]}
        pendingIds={[]}
        modelInstalling={false}
        modelQueued={false}
        modelBusy={false}
        onModelIdChange={vi.fn()}
        onInstallModel={onInstallModel}
        outW={null}
        outH={null}
        restorer={null}
        usduEnabled={false}
        effectiveScale={2}
      />
    )
    const modelTrigger = screen.getByRole("combobox", { name: "Upscale model" })
    await userEvent.click(screen.getByText("Upscale model"))
    // A wrapping <label> used to forward this click as a press on the first
    // button inside the row.
    expect(onInstallModel).not.toHaveBeenCalled()
    expect(modelTrigger).toHaveFocus()
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument()
  })

  it("the USDU Scale caption names its select", async () => {
    const onUsduScaleChange = vi.fn()
    render(
      <RefineUsduControls
        usduEnabled
        onUsduEnabledChange={vi.fn()}
        usduScale={2}
        onUsduScaleChange={onUsduScaleChange}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        usduReady
        usduInstalling={false}
        usduQueued={false}
        usduBusy={false}
        turboArch={false}
        onEnsureUsdu={vi.fn()}
      />
    )
    const trigger = screen.getByRole("combobox", { name: "Scale" })
    await userEvent.click(screen.getByText("Scale"))
    expect(trigger).toHaveFocus()
    expect(onUsduScaleChange).not.toHaveBeenCalled()
  })

  it("turning USDU on downloads its model only when it isn't there yet", async () => {
    const user = userEvent.setup()
    const onUsduEnabledChange = vi.fn()
    const onEnsureUsdu = vi.fn()
    const usdu = (usduReady: boolean) => (
      <RefineUsduControls
        usduEnabled={false}
        onUsduEnabledChange={onUsduEnabledChange}
        usduScale={2}
        onUsduScaleChange={vi.fn()}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        usduReady={usduReady}
        usduInstalling={false}
        usduQueued={false}
        usduBusy={false}
        turboArch={false}
        onEnsureUsdu={onEnsureUsdu}
      />
    )
    const { rerender } = render(usdu(true))
    await user.click(
      screen.getByRole("switch", { name: /Ultimate SD Upscale/ })
    )
    expect(onUsduEnabledChange).toHaveBeenLastCalledWith(true)
    expect(onEnsureUsdu).not.toHaveBeenCalled()

    rerender(usdu(false))
    await user.click(
      screen.getByRole("switch", { name: /Ultimate SD Upscale/ })
    )
    expect(onEnsureUsdu).toHaveBeenCalledTimes(1)
  })

  it("offers Uninstall for an installed USDU, asking first", async () => {
    const user = userEvent.setup()
    const onUninstallUsdu = vi.fn(async () => {})
    const usdu = (usduReady: boolean) => (
      <RefineUsduControls
        usduEnabled={false}
        onUsduEnabledChange={vi.fn()}
        usduScale={2}
        onUsduScaleChange={vi.fn()}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        usduReady={usduReady}
        usduInstalling={false}
        usduQueued={false}
        usduBusy={false}
        turboArch={false}
        onEnsureUsdu={vi.fn()}
        onUninstallUsdu={onUninstallUsdu}
      />
    )
    const { rerender } = render(usdu(true))
    await user.click(
      screen.getByRole("button", { name: "Uninstall Ultimate SD Upscale" })
    )
    await user.click(await screen.findByRole("button", { name: "Uninstall" }))
    expect(onUninstallUsdu).toHaveBeenCalledTimes(1)

    // Not installed: Install instead, no Uninstall.
    rerender(usdu(false))
    expect(
      screen.queryByRole("button", { name: "Uninstall Ultimate SD Upscale" })
    ).toBeNull()
  })

  it("a model picked from the list is the one used, and Download asks for that model", async () => {
    const user = userEvent.setup()
    const onModelIdChange = vi.fn()
    const onInstallModel = vi.fn()
    const select = (selected: (typeof models)[number]) => (
      <RefineModelSelect
        models={models}
        selected={selected}
        installingId={null}
        queuedIds={[]}
        pendingIds={[]}
        modelInstalling={false}
        modelQueued={false}
        modelBusy={false}
        onModelIdChange={onModelIdChange}
        onInstallModel={onInstallModel}
        width={512}
        height={512}
        outW={1024}
        outH={1024}
        restorer={null}
        usduEnabled={false}
        effectiveScale={2}
      />
    )
    const { rerender } = render(select(models[0]!))
    await user.click(screen.getByRole("combobox", { name: "Upscale model" }))
    await user.click(await screen.findByRole("option", { name: /Need/ }))
    expect(onModelIdChange).toHaveBeenCalledWith("need")

    rerender(select(models[1]!))
    await user.click(screen.getByRole("button", { name: /Download Need/ }))
    expect(onInstallModel).toHaveBeenCalledWith("need")
  })
})
