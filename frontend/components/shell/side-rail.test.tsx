/** @vitest-environment jsdom */
import { render, screen } from "@testing-library/react"
import { describe, expect, it } from "vitest"
import {
  SideRail,
  SideRailBody,
  SideRailHandle,
  SideRailHeader,
} from "./side-rail"

describe("side-rail", () => {
  it("a rail header shows its title, the count after it, and its action", () => {
    const { rerender } = render(
      <SideRail open side="left">
        <SideRailHeader title="Gallery" />
        <SideRailBody>
          <span>content</span>
        </SideRailBody>
      </SideRail>
    )
    expect(screen.getByText("Gallery")).toBeInTheDocument()
    expect(screen.getByText("content")).toBeInTheDocument()

    rerender(
      <SideRail open side="right">
        <SideRailHeader
          title="Jobs"
          count={3}
          action={<button type="button">Reveal</button>}
        />
      </SideRail>
    )
    expect(screen.getByText("Jobs • 3")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Reveal" })).toBeInTheDocument()
  })

  it("a handle shows its count badge and anything placed inside it", () => {
    render(
      <>
        <SideRailHandle
          side="left"
          open
          offset="20rem"
          icon={<span>L</span>}
          count={2}
          tooltip="Open left"
          aria-label="left-handle"
        />
        <SideRailHandle
          side="right"
          open={false}
          offset="20rem"
          icon={<span>R</span>}
          aria-label="right-handle"
        >
          <span>child</span>
        </SideRailHandle>
      </>
    )
    expect(
      screen.getByRole("button", { name: "left-handle" })
    ).toHaveTextContent("2")
    expect(
      screen.getByRole("button", { name: "right-handle" })
    ).toHaveTextContent("child")
  })

  it("takes a closed rail out of the tab order and the accessibility tree", () => {
    const { rerender } = render(
      <SideRail open side="right">
        <button type="button">Delete image</button>
      </SideRail>
    )
    const rail = screen.getByRole("complementary")
    expect(rail).not.toHaveAttribute("inert")
    expect(rail).not.toHaveAttribute("aria-hidden")

    rerender(
      <SideRail open={false} side="right">
        <button type="button">Delete image</button>
      </SideRail>
    )
    // `inert` drops the hidden buttons from Tab and from screen readers in one go.
    expect(rail).toHaveAttribute("inert")
  })

  it("tells assistive tech whether its rail is open", () => {
    const { rerender } = render(
      <SideRailHandle
        side="left"
        open={false}
        offset="20rem"
        icon={<span />}
        aria-label="Open advanced"
      />
    )
    expect(
      screen.getByRole("button", { name: "Open advanced" })
    ).toHaveAttribute("aria-expanded", "false")
    rerender(
      <SideRailHandle
        side="left"
        open
        offset="20rem"
        icon={<span />}
        aria-label="Close advanced"
      />
    )
    expect(
      screen.getByRole("button", { name: "Close advanced" })
    ).toHaveAttribute("aria-expanded", "true")
  })
})
