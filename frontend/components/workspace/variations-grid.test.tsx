/** @vitest-environment jsdom */
import { afterEach, describe, expect, it, vi } from "vitest"
import { cleanup, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { makeGalleryItem } from "@/test/fixtures"
import { VariationsGrid, variationsGridColumns } from "./variations-grid"

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => p,
}))

const image = (id: string, seed: number) =>
  makeGalleryItem({
    id,
    path: `/g/${id}.png`,
    metadataJson: JSON.stringify({ prompt: "fox", values: { seed } }),
  })

function renderGrid(props: Partial<Parameters<typeof VariationsGrid>[0]> = {}) {
  const onSelectImage = vi.fn()
  const onSelectLive = vi.fn()
  render(
    <VariationsGrid
      slots={[image("a", 41), "live", "queued", "empty"]}
      selectedId="a"
      livePreviewSrc="asset://live.png"
      srcFor={(item) => `asset://${item.path}`}
      tileWidth={512}
      tileHeight={768}
      onSelectImage={onSelectImage}
      onSelectLive={onSelectLive}
      {...props}
    />
  )
  return { onSelectImage, onSelectLive }
}

afterEach(() => cleanup())

describe("VariationsGrid", () => {
  it("lays batches out as square a grid as fits", () => {
    expect([2, 3, 4, 5, 6, 7, 8].map(variationsGridColumns)).toEqual([
      2, 3, 2, 3, 3, 4, 4,
    ])
  })

  it("shows every slot in batch order and says where missing images are", () => {
    renderGrid()
    expect(
      screen.getByRole("group", { name: "Variations, 4 images" })
    ).toBeInTheDocument()
    const saved = screen.getByRole("button", {
      name: "Variation 1 of 4, seed 41",
    })
    expect(saved).toHaveAttribute("aria-pressed", "true")
    expect(saved.querySelector("img")).toHaveAttribute(
      "src",
      "asset:///g/a.png"
    )
    expect(screen.getByText("41")).toBeInTheDocument()
    const live = screen.getByRole("button", {
      name: "Variation 2 of 4, generating",
    })
    expect(live.querySelector("img")).toHaveAttribute("src", "asset://live.png")
    expect(
      screen.getByRole("img", { name: "Variation 3 of 4, waiting" })
    ).toBeInTheDocument()
    expect(
      screen.getByRole("img", { name: "Variation 4 of 4, no image" })
    ).toBeInTheDocument()
  })

  it("picks a saved image or the live one to show alone", async () => {
    const { onSelectImage, onSelectLive } = renderGrid({ selectedId: null })
    const saved = screen.getByRole("button", {
      name: "Variation 1 of 4, seed 41",
    })
    expect(saved).toHaveAttribute("aria-pressed", "false")
    await userEvent.click(saved)
    expect(onSelectImage).toHaveBeenCalledWith("a")
    await userEvent.click(
      screen.getByRole("button", { name: "Variation 2 of 4, generating" })
    )
    expect(onSelectLive).toHaveBeenCalledTimes(1)
  })

  it("shows a spinner on the live tile until its first frame", () => {
    renderGrid({ livePreviewSrc: null })
    const live = screen.getByRole("button", {
      name: "Variation 2 of 4, generating",
    })
    expect(live.querySelector("img")).toBeNull()
    expect(live).toHaveTextContent("Generating…")
  })
})
