/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { EXAMPLE_PROMPTS, MediaStage } from "./media-stage"

vi.mock("@/components/workspace", () => ({
  StageImage: ({
    src,
    overlay,
    onLoad,
    onOpen,
  }: {
    src: string
    overlay?: boolean
    onLoad?: () => void
    onOpen?: () => void
  }) => (
    <button
      type="button"
      data-overlay={overlay ? "1" : "0"}
      onClick={() => {
        onOpen?.()
        onLoad?.()
      }}
    >
      {src}
    </button>
  ),
}))

describe("MediaStage", () => {
  it("covers live, preview, empty", async () => {
    const onOpen = vi.fn()
    const onPromote = vi.fn()
    const { rerender } = render(
      <MediaStage
        showLiveStage
        livePreviewSrc="/live.png"
        pendingPreviewSrc="/pending.png"
        previewSrc={null}
        stageWidth={512}
        stageHeight={512}
        studioLabel="Image"
        onOpenLightbox={onOpen}
        onPromotePending={onPromote}
      />
    )
    expect(screen.getByText("/live.png")).toBeInTheDocument()
    screen.getByText("/pending.png").click()
    expect(onPromote).toHaveBeenCalledWith("/pending.png")

    rerender(
      <MediaStage
        showLiveStage
        livePreviewSrc={null}
        pendingPreviewSrc={null}
        previewSrc={null}
        stageWidth={512}
        stageHeight={512}
        studioLabel="Image"
        onOpenLightbox={onOpen}
        onPromotePending={onPromote}
      />
    )

    rerender(
      <MediaStage
        showLiveStage={false}
        livePreviewSrc={null}
        pendingPreviewSrc={null}
        previewSrc="/prev.png"
        stageWidth={512}
        stageHeight={512}
        studioLabel="Image"
        onOpenLightbox={onOpen}
        onPromotePending={onPromote}
      />
    )
    screen.getByText("/prev.png").click()
    expect(onOpen).toHaveBeenCalled()

    rerender(
      <MediaStage
        showLiveStage={false}
        livePreviewSrc={null}
        pendingPreviewSrc={null}
        previewSrc={null}
        stageWidth={512}
        stageHeight={512}
        studioLabel="Video"
        onOpenLightbox={onOpen}
        onPromotePending={onPromote}
      />
    )
    expect(screen.getByText("Video Studio")).toBeInTheDocument()
    expect(
      screen.getByText(/Video generation isn.t available yet/)
    ).toBeInTheDocument()
    expect(screen.queryByText(EXAMPLE_PROMPTS[0])).toBeNull()
  })

  it("empty stage gives a hint and puts a clicked example in the prompt box", async () => {
    const user = userEvent.setup()
    const onUseExample = vi.fn()
    render(
      <MediaStage
        showLiveStage={false}
        livePreviewSrc={null}
        pendingPreviewSrc={null}
        previewSrc={null}
        stageWidth={512}
        stageHeight={512}
        studioLabel="Image"
        canGenerate
        onUseExample={onUseExample}
        onOpenLightbox={vi.fn()}
        onPromotePending={vi.fn()}
      />
    )
    expect(
      screen.getByText(/Describe what you want to see/)
    ).toBeInTheDocument()
    expect(screen.getAllByRole("button")).toHaveLength(EXAMPLE_PROMPTS.length)
    await user.click(screen.getByRole("button", { name: EXAMPLE_PROMPTS[1] }))
    expect(onUseExample).toHaveBeenCalledWith(EXAMPLE_PROMPTS[1])
  })

  it("fades the old still while a new image has no frame yet", () => {
    const props = {
      showLiveStage: false,
      livePreviewSrc: null,
      pendingPreviewSrc: null,
      previewSrc: "/old.png",
      stageWidth: 512,
      stageHeight: 512,
      studioLabel: "Image",
      onOpenLightbox: vi.fn(),
      onPromotePending: vi.fn(),
    }
    const { container, rerender } = render(<MediaStage {...props} />)
    expect(container.querySelector("[data-dimmed]")).toBeNull()
    rerender(<MediaStage {...props} dimStill />)
    expect(container.querySelector("[data-dimmed]")).toHaveClass("opacity-40")
  })
})
