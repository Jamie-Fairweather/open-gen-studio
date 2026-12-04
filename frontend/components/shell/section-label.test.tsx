/** @vitest-environment jsdom */
import { render, screen } from "@testing-library/react"
import { describe, expect, it } from "vitest"
import { SectionLabel } from "./section-label"

describe("SectionLabel", () => {
  it("stamps a section with the one label style", () => {
    render(<SectionLabel>Models</SectionLabel>)
    const label = screen.getByText("Models")
    expect(label.tagName).toBe("P")
    for (const c of [
      "text-2xs",
      "font-medium",
      "tracking-label",
      "uppercase",
      "text-muted-foreground",
    ]) {
      expect(label).toHaveClass(c)
    }
    expect(label).not.toHaveClass("font-mono")
  })

  it("renders as a heading or span and takes Geist Mono for list groups", () => {
    render(
      <>
        <SectionLabel as="h2">Generate defaults</SectionLabel>
        <SectionLabel mono as="span" className="mb-2">
          Queue
        </SectionLabel>
      </>
    )
    expect(
      screen.getByRole("heading", { level: 2, name: "Generate defaults" })
    ).toHaveClass("tracking-label")
    const queue = screen.getByText("Queue")
    expect(queue.tagName).toBe("SPAN")
    expect(queue).toHaveClass("font-mono", "mb-2", "tracking-label")
  })

  it("lets a caller recolour it without losing the rest", () => {
    render(
      <SectionLabel as="span" className="text-foreground">
        Recommended
      </SectionLabel>
    )
    const label = screen.getByText("Recommended")
    expect(label).toHaveClass("text-foreground", "text-2xs")
    expect(label).not.toHaveClass("text-muted-foreground")
  })
})
