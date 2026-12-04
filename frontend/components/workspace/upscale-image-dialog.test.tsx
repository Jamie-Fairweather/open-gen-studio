/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { makeGalleryItem, makeUpscaler } from "@/test/fixtures"
import type { UpscalePicks } from "@/lib/upscale-image"

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => `asset://${p}`,
  invoke: vi.fn(),
}))

// The refine sliders' ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

import {
  UpscaleImageDialog,
  type UpscaleImageDialogProps,
} from "./upscale-image-dialog"

const item = makeGalleryItem({ id: "g7", path: "C:/gallery/fox.png" })
const sr = makeUpscaler({ name: "Nomos2" })

const picks: UpscalePicks = {
  modelId: sr.id,
  usduEnabled: false,
  usduScale: 2,
  usduSteps: 12,
  usduDenoise: 0.25,
}

function dialog(extra: Partial<UpscaleImageDialogProps> = {}) {
  const props: UpscaleImageDialogProps = {
    item,
    onOpenChange: vi.fn(),
    initialPicks: picks,
    refineBlocked: null,
    arch: "sdxl",
    models: [sr],
    usduReady: true,
    installingId: null,
    queuedIds: [],
    pendingIds: [],
    onInstallModel: vi.fn(),
    onEnsureUsdu: vi.fn(),
    onUpscale: vi.fn(),
    ...extra,
  }
  return { props, ui: <UpscaleImageDialog {...props} /> }
}

describe("UpscaleImageDialog", () => {
  it("queues a plain upscale of the image with the picked model", async () => {
    const { props, ui } = dialog()
    render(ui)
    expect(
      await screen.findByRole("dialog", { name: "Upscale image" })
    ).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Upscale" }))
    expect(props.onUpscale).toHaveBeenCalledWith(item, {
      modelId: sr.id,
      usdu: false,
    })
  })

  it("shows the output size once the image loads, and refines when asked", async () => {
    const { props, ui } = dialog()
    render(ui)
    const preview = (await screen.findByRole("dialog")).querySelector("img")!
    // Versioned by the row, so a reused path never shows a cached picture.
    expect(preview.getAttribute("src")).toBe("asset://C:/gallery/fox.png?v=g7")
    Object.defineProperty(preview, "naturalWidth", { value: 1024 })
    Object.defineProperty(preview, "naturalHeight", { value: 768 })
    fireEvent.load(preview)
    expect(screen.getByText(/1024×768 → 4096×3072/)).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("switch", { name: "Ultimate SD Upscale" })
    )
    expect(screen.getByText(/1024×768 → 2048×1536/)).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Upscale and refine" })
    )
    expect(props.onUpscale).toHaveBeenCalledWith(item, {
      modelId: sr.id,
      usdu: true,
      usduScale: 2,
      usduSteps: 12,
      usduDenoise: 0.25,
    })
  })

  it("keeps the refine off, and says why, when the image can't be refined", async () => {
    const reason =
      "Flux Dev isn't installed, so this image can only be upscaled."
    const { props, ui } = dialog({
      refineBlocked: reason,
      initialPicks: { ...picks, usduEnabled: true },
    })
    render(ui)
    expect(await screen.findByText(reason)).toBeInTheDocument()
    const toggle = screen.getByRole("switch", { name: "Ultimate SD Upscale" })
    expect(toggle).toHaveAttribute("aria-checked", "false")
    expect(toggle).toHaveAttribute("data-disabled")
    await userEvent.click(screen.getByRole("button", { name: "Upscale" }))
    expect(props.onUpscale).toHaveBeenCalledWith(item, {
      modelId: sr.id,
      usdu: false,
    })
  })

  it("waits for the model download before it can queue", async () => {
    const { props, ui } = dialog({ models: [{ ...sr, ready: false }] })
    render(ui)
    expect(
      await screen.findByText("Download Nomos2 first.")
    ).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Upscale" })).toBeDisabled()
    await userEvent.click(
      screen.getByRole("button", { name: "Download Nomos2" })
    )
    expect(props.onInstallModel).toHaveBeenCalledWith(sr.id)
  })

  it("is closed without an image", () => {
    const { ui } = dialog({ item: null })
    render(ui)
    expect(screen.queryByRole("dialog")).toBeNull()
  })
})
