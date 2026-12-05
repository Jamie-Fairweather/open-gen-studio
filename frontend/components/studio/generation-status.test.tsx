/** @vitest-environment jsdom */
import { describe, expect, it } from "vitest"
import { render, screen } from "@testing-library/react"
import { GenerationStatus } from "./generation-status"

describe("GenerationStatus", () => {
  it("shows nothing while the lane is idle", () => {
    const { container } = render(
      <GenerationStatus
        lane={{ state: "idle", message: null, step: null, max: null }}
      />
    )
    expect(container).toBeEmptyDOMElement()
  })

  it("shows upscale and queue stage lines before the first step", () => {
    const { rerender } = render(
      <GenerationStatus
        lane={{
          state: "running",
          message: "Installing Ultimate SD Upscale…",
          step: null,
          max: null,
        }}
      />
    )
    expect(screen.getByRole("status")).toHaveTextContent(
      "Installing Ultimate SD Upscale…"
    )
    rerender(
      <GenerationStatus
        lane={{
          state: "running",
          message: "Submitting prompt to ComfyUI…",
          step: null,
          max: null,
        }}
      />
    )
    expect(screen.getByRole("status")).toHaveTextContent(
      "Submitting prompt to ComfyUI…"
    )
  })

  it("shows the step and fills its bar while sampling", () => {
    const { container } = render(
      <GenerationStatus
        lane={{ state: "running", message: "Generating…", step: 5, max: 20 }}
      />
    )
    expect(screen.getByRole("status")).toHaveTextContent("Generating…5/20")
    expect(container.querySelector("[style]")).toHaveStyle({ width: "25%" })
  })

  it("says Paused or Waiting without a frozen step", () => {
    const { container, rerender } = render(
      <GenerationStatus
        lane={{ state: "paused", message: "Paused", step: null, max: null }}
      />
    )
    expect(screen.getByRole("status")).toHaveTextContent(/^Paused$/)
    expect(container.querySelector("[style]")).toBeNull()
    rerender(
      <GenerationStatus
        lane={{
          state: "queued",
          message: "Waiting in the queue",
          step: null,
          max: null,
        }}
      />
    )
    expect(screen.getByRole("status")).toHaveTextContent(
      /^Waiting in the queue$/
    )
  })
})
