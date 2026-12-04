/** @vitest-environment jsdom */
import { describe, expect, it } from "vitest"
import { render, screen } from "@testing-library/react"
import { Slider } from "./slider"

describe("Slider", () => {
  it("names the range input itself, not just the group around it", () => {
    render(<Slider aria-label="Size" min={0} max={10} value={[4]} />)
    // Base UI hides the thumb until it has measured the track, which jsdom never
    // does, and hidden elements compute no name: check the attribute instead.
    const input = screen.getByRole("slider", { hidden: true })
    expect(input).toHaveAttribute("aria-label", "Size")
    expect(input).toHaveAttribute("aria-valuenow", "4")
    expect(screen.getByRole("group", { hidden: true })).not.toHaveAttribute(
      "aria-label"
    )
  })
})
