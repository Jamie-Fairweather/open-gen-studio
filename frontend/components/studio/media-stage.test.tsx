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
  /** The stage with nothing to show; `props` fill in what there is. */
  function stage(props: Partial<React.ComponentProps<typeof MediaStage>> = {}) {
    return (
      <MediaStage
        showLiveStage={false}
        livePreviewSrc={null}
        pendingPreviewSrc={null}
        previewSrc={null}
        stageWidth={512}
        stageHeight={512}
        studioLabel="Image"
        onOpenLightbox={vi.fn()}
        onPromotePending={vi.fn()}
        {...props}
      />
    )
  }

  it("while generating it shows the live frame, and a click on the finished image puts it on stage", () => {
    const onPromote = vi.fn()
    render(
      stage({
        showLiveStage: true,
        livePreviewSrc: "/live.png",
        pendingPreviewSrc: "/pending.png",
        onPromotePending: onPromote,
      })
    )
    expect(screen.getByText("/live.png")).toBeInTheDocument()
    screen.getByText("/pending.png").click()
    expect(onPromote).toHaveBeenCalledWith("/pending.png")
  })

  it("a click on the image on stage opens it full size", () => {
    const onOpen = vi.fn()
    render(stage({ previewSrc: "/prev.png", onOpenLightbox: onOpen }))
    screen.getByText("/prev.png").click()
    expect(onOpen).toHaveBeenCalled()
  })

  it("the Video studio says video isn't available yet, with no example prompts", () => {
    render(stage({ studioLabel: "Video" }))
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
