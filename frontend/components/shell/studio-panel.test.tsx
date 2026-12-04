/** @vitest-environment jsdom */
import { render, screen } from "@testing-library/react"
import { describe, expect, it } from "vitest"
import {
  StudioPanel,
  StudioPanelBody,
  StudioPanelColumn,
  StudioPanelFooter,
  StudioPanelHeader,
} from "./studio-panel"

describe("studio-panel", () => {
  it("renders header/body/footer variants", () => {
    render(
      <StudioPanel className="extra">
        <StudioPanelHeader title="Title" />
        <StudioPanelHeader
          title="With"
          description="desc"
          action={<button>Act</button>}
        />
        <StudioPanelHeader title="EmptyDesc" description="" />
        <StudioPanelBody className="body">
          <span>Body</span>
        </StudioPanelBody>
        <StudioPanelColumn>
          <span>Col</span>
        </StudioPanelColumn>
        <StudioPanelFooter className="foot">
          <span>Foot</span>
        </StudioPanelFooter>
      </StudioPanel>
    )
    expect(screen.getByText("Title")).toBeInTheDocument()
    expect(screen.getByText("desc")).toBeInTheDocument()
    expect(screen.getByText("Act")).toBeInTheDocument()
    expect(screen.getByText("Body")).toBeInTheDocument()
    expect(screen.getByText("Col")).toBeInTheDocument()
    expect(screen.getByText("Foot")).toBeInTheDocument()
  })

  it("keeps the header at the panel width unless told to match a wider body", () => {
    const row = (title: string) =>
      screen.getByRole("heading", { level: 1, name: title }).closest("header")!
        .firstElementChild!
    render(
      <>
        <StudioPanelHeader title="Narrow" />
        <StudioPanelHeader title="Wide" maxWidth="max-w-5xl" />
      </>
    )
    expect(row("Narrow")).toHaveClass("max-w-2xl")
    expect(row("Wide")).toHaveClass("max-w-5xl")
    expect(row("Wide")).not.toHaveClass("max-w-2xl")
  })
})
