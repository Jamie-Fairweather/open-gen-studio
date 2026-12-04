import { beforeEach, describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import {
  makeBlueprint,
  makeGalleryItem,
  makeGalleryRecipe,
  makeUpscaler,
} from "@/test/fixtures"
import type { HostFns } from "@/test/mocks/host"

const parseGalleryRecipe = vi.fn<HostFns["parseGalleryRecipe"]>(() => null)

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    gallerySrc: (p: string) => `asset://${p}`,
    parseGalleryRecipe: (...a: Parameters<typeof parseGalleryRecipe>) =>
      parseGalleryRecipe(...a),
  })
})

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

// The dialog's ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

import { useStudioStore } from "@/components/studio/store"
import { StudioUpscaleDialog } from "./studio-upscale-dialog"

const item = makeGalleryItem({ id: "g1", path: "C:/gallery/fox.png" })
const sr = makeUpscaler({ name: "Nomos2" })

describe("StudioUpscaleDialog", () => {
  const upscale = vi.fn(async () => {})

  beforeEach(() => {
    upscale.mockClear()
    parseGalleryRecipe.mockReturnValue(
      makeGalleryRecipe({ blueprintId: "krea", blueprintName: "Krea 2" })
    )
    useStudioStore.setState({
      upscaleTarget: item,
      handleUpscaleGalleryImage: upscale,
      blueprints: [makeBlueprint({ id: "krea", arch: "krea2" })],
      upscaleModels: [sr],
      upscaleModelId: sr.id,
      usduEnabled: false,
      usduScale: 2,
      usduSteps: 30,
      usduDenoise: 0.5,
    })
  })

  it("opens for the store's image and refines with its arch's stock settings", async () => {
    render(<StudioUpscaleDialog />)
    await userEvent.click(
      await screen.findByRole("switch", { name: "Ultimate SD Upscale" })
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Upscale and refine" })
    )
    expect(upscale).toHaveBeenCalledWith(item, {
      modelId: sr.id,
      usdu: true,
      usduScale: 2,
      usduSteps: 8,
      usduDenoise: 0.15,
    })
  })

  it("only upscales an image whose Blueprint is gone", async () => {
    useStudioStore.setState({ blueprints: [], usduEnabled: true })
    render(<StudioUpscaleDialog />)
    expect(
      await screen.findByText(
        "Krea 2 isn't installed, so this image can only be upscaled."
      )
    ).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Upscale" }))
    expect(upscale).toHaveBeenCalledWith(item, { modelId: sr.id, usdu: false })
  })

  it("closes through the store", async () => {
    render(<StudioUpscaleDialog />)
    await userEvent.click(await screen.findByRole("button", { name: "Cancel" }))
    expect(useStudioStore.getState().upscaleTarget).toBeNull()
  })
})
