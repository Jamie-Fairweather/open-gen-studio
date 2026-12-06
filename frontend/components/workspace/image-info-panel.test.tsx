/** @vitest-environment jsdom */
import { beforeEach, describe, expect, it, vi } from "vitest"
import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const notifySuccess = vi.fn()
const notifyError = vi.fn()
vi.mock("@/lib/notify", () => ({
  notifySuccess: (...a: unknown[]) => notifySuccess(...a),
  notifyError: (...a: unknown[]) => notifyError(...a),
}))

import type { ImageInfo } from "@/lib/image-info"
import { ImageInfoPanel } from "./image-info-panel"

// ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

const info: ImageInfo = {
  prompt: "a red fox in snow",
  negative: "blurry",
  seed: 777,
  blueprint: "SDXL Base",
  width: 1024,
  height: 1024,
  steps: 28,
  cfg: 6.5,
  guidance: null,
  sampler: "dpmpp_2m",
  scheduler: null,
  loras: [],
  varyStrength: null,
  varyMode: null,
  controlNet: null,
  styleStrength: null,
  layout: [],
  source: null,
  fromChat: false,
  keepUntouchedApplied: false,
}

const writeText = vi.fn(async (_text: string) => {})

describe("ImageInfoPanel", () => {
  beforeEach(() => {
    writeText.mockClear()
    notifySuccess.mockClear()
  })

  /** userEvent.setup() installs its own clipboard, so ours goes on after it. */
  function setup() {
    const user = userEvent.setup()
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    })
    return user
  }

  it("copies the prompt, negative, seed, or everything at once", async () => {
    const user = setup()
    render(<ImageInfoPanel info={info} />)

    await user.click(screen.getByRole("button", { name: "Copy prompt" }))
    expect(writeText).toHaveBeenLastCalledWith("a red fox in snow")
    await user.click(
      screen.getByRole("button", { name: "Copy negative prompt" })
    )
    expect(writeText).toHaveBeenLastCalledWith("blurry")
    await user.click(screen.getByRole("button", { name: "Copy seed" }))
    expect(writeText).toHaveBeenLastCalledWith("777")
    await user.click(screen.getByRole("button", { name: "Copy all" }))
    expect(writeText.mock.lastCall?.[0]).toBe(
      [
        "a red fox in snow",
        "Negative prompt: blurry",
        "Blueprint: SDXL Base",
        "Size: 1024 × 1024",
        "Seed: 777",
        "Steps: 28",
        "CFG: 6.5",
        "Sampler: DPM++ 2M",
      ].join("\n")
    )
    await waitFor(() => expect(notifySuccess).toHaveBeenCalledWith("Copied"))
  })

  it("says when the file is bigger than the generate size (Refine upscaled it)", () => {
    const { rerender } = render(
      <ImageInfoPanel info={info} savedSize={{ w: 1024, h: 1024 }} />
    )
    expect(screen.queryByText(/refined/)).toBeNull()
    rerender(<ImageInfoPanel info={info} savedSize={{ w: 2048, h: 2048 }} />)
    expect(screen.getByText("2048 × 2048 (refined)")).toBeInTheDocument()
  })

  it("links to the image it was made from", async () => {
    const user = setup()
    const onShowSource = vi.fn()
    const { rerender } = render(
      <ImageInfoPanel
        info={{ ...info, source: { id: "g1", madeBy: "upscale" } }}
        onShowSource={onShowSource}
      />
    )
    expect(screen.getByText("Made from")).toBeInTheDocument()
    expect(screen.getByText("by Upscale")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Source image" }))
    expect(onShowSource).toHaveBeenCalledWith("g1")
    // Copy all stays the settings: the link is not one.
    await user.click(screen.getByRole("button", { name: "Copy all" }))
    expect(writeText.mock.lastCall?.[0]).not.toContain("Made from")

    rerender(
      <ImageInfoPanel
        info={{ ...info, source: { id: "g2", madeBy: "vary" } }}
        onShowSource={onShowSource}
      />
    )
    expect(screen.getByText("by Vary")).toBeInTheDocument()

    rerender(
      <ImageInfoPanel
        info={{ ...info, source: { id: "g3", madeBy: "remove-background" } }}
        onShowSource={onShowSource}
      />
    )
    expect(screen.getByText("by Remove background")).toBeInTheDocument()

    // Made from scratch, or nowhere to jump to: no link.
    rerender(<ImageInfoPanel info={info} onShowSource={onShowSource} />)
    expect(screen.queryByText("Made from")).toBeNull()
    rerender(
      <ImageInfoPanel
        info={{ ...info, source: { id: "g1", madeBy: "vary" } }}
      />
    )
    expect(screen.queryByRole("button", { name: "Source image" })).toBeNull()
  })

  it("tags a chat picture and explains Reuse on a blended edit", () => {
    const { rerender } = render(<ImageInfoPanel info={info} />)
    expect(screen.queryByText("From chat")).toBeNull()
    expect(screen.queryByText(/Reuse rebuilds the raw edit/)).toBeNull()

    rerender(<ImageInfoPanel info={{ ...info, fromChat: true }} />)
    expect(screen.getByText("From chat")).toBeInTheDocument()
    expect(screen.queryByText(/Reuse rebuilds the raw edit/)).toBeNull()

    rerender(
      <ImageInfoPanel
        info={{ ...info, fromChat: true, keepUntouchedApplied: true }}
      />
    )
    expect(screen.getByText("From chat")).toBeInTheDocument()
    expect(
      screen.getByText(
        /Reuse rebuilds the raw edit, not this blended picture\./
      )
    ).toBeInTheDocument()
  })

  it("says plainly when an image recorded nothing", () => {
    render(
      <ImageInfoPanel
        info={{
          ...info,
          prompt: null,
          negative: null,
          seed: null,
          blueprint: null,
          width: null,
          height: null,
          steps: null,
          cfg: null,
          sampler: null,
        }}
      />
    )
    expect(screen.getByText("No prompt recorded.")).toBeInTheDocument()
    expect(
      screen.getByText("No settings recorded for this image.")
    ).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "Copy seed" })).toBeNull()
  })
})
