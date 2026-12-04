/** @vitest-environment jsdom */
import { render, screen } from "@testing-library/react"
import { renderToStaticMarkup } from "react-dom/server"
import { describe, expect, it, vi } from "vitest"

vi.mock("next/font/google", () => ({
  Outfit: () => ({ variable: "--font-sans", className: "" }),
  Geist_Mono: () => ({ variable: "--font-mono", className: "" }),
}))
vi.mock("./globals.css", () => ({}))
vi.mock("@/components/shell/crash-screen", () => ({
  CrashScreen: ({
    error,
    variant = "window",
  }: {
    error: Error
    variant?: string
  }) => (
    <div data-testid="crash" data-variant={variant}>
      {error.message}
    </div>
  ),
}))

import StudioPageError from "./(studio)/error"
import RootError from "./error"
import GlobalError from "./global-error"

describe("error boundaries", () => {
  it("root error covers the window", () => {
    render(
      <RootError error={new Error("shell broke")} unstable_retry={vi.fn()} />
    )
    const crash = screen.getByTestId("crash")
    expect(crash).toHaveAttribute("data-variant", "window")
    expect(crash).toHaveTextContent("shell broke")
  })

  it("studio page error stays inside the studio layout", () => {
    render(
      <StudioPageError
        error={new Error("page broke")}
        unstable_retry={vi.fn()}
      />
    )
    expect(screen.getByTestId("crash")).toHaveAttribute("data-variant", "panel")
  })

  it("global error renders its own document with the crash screen", () => {
    const html = renderToStaticMarkup(
      <GlobalError error={new Error("layout broke")} unstable_retry={vi.fn()} />
    )
    expect(html).toMatch(/^<html lang="en" class="dark antialiased --font-sans/)
    expect(html).toContain('<body class="font-sans">')
    expect(html).toContain('data-variant="window"')
    expect(html).toContain("layout broke")
  })
})
