/** @vitest-environment jsdom */
import type React from "react"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import { expectNoAxeViolations } from "@/test/axe"

import { StartModeStep } from "./start-mode-step"

function renderStep(
  props: Partial<React.ComponentProps<typeof StartModeStep>> = {}
) {
  return render(
    <StartModeStep
      selected={null}
      onSelect={() => {}}
      onContinue={() => {}}
      {...props}
    />
  )
}

describe("StartModeStep", () => {
  it("shows a Studio and a Chat card, Studio first and picked until the user picks", async () => {
    renderStep()
    expect(screen.getByText("How do you want to start?")).toBeInTheDocument()
    expect(screen.getByText("Setup · Start")).toBeInTheDocument()
    const group = screen.getByRole("radiogroup")
    expect(group).toHaveAccessibleName(/Pick the way you like to work/)
    const chat = screen.getByRole("radio", { name: "Chat" })
    const studio = screen.getByRole("radio", { name: "Studio" })
    expect(studio).toHaveAttribute("aria-checked", "true")
    expect(chat).toHaveAttribute("aria-checked", "false")
    // Studio comes first: this is Open Gen Studio.
    expect(
      studio.compareDocumentPosition(chat) & Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy()
    expect(chat).toHaveAccessibleDescription(
      "Describe what you want, then keep asking for changes."
    )
    expect(studio).toHaveAccessibleDescription(
      "Full control: pick a Blueprint, tune settings, edit and upscale by hand."
    )
    // Each card has its drawing, hidden from screen readers (the text says it all).
    for (const card of [chat, studio]) {
      const svg = card.querySelector("svg")
      expect(svg).toHaveAttribute("aria-hidden", "true")
    }
    await expectNoAxeViolations()
  })

  it("shows the user's pick and reports a new one", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    renderStep({ selected: "studio", onSelect })
    expect(screen.getByRole("radio", { name: "Studio" })).toHaveAttribute(
      "aria-checked",
      "true"
    )
    await user.click(screen.getByRole("radio", { name: "Chat" }))
    expect(onSelect).toHaveBeenCalledWith("chat")
  })

  it("moves the pick with the arrow keys", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    renderStep({ onSelect })
    screen.getByRole("radio", { name: "Studio" }).focus()
    await user.keyboard("{ArrowRight}")
    expect(onSelect).toHaveBeenCalledWith("chat")
  })

  it("continues with the mode shown as picked, and has Back only when given one", async () => {
    const user = userEvent.setup()
    const onContinue = vi.fn()
    const { rerender } = renderStep({ onContinue })
    expect(
      screen.queryByRole("button", { name: "Back" })
    ).not.toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(onContinue).toHaveBeenCalledWith("studio")

    const onBack = vi.fn()
    rerender(
      <StartModeStep
        selected="studio"
        onSelect={() => {}}
        onContinue={onContinue}
        onBack={onBack}
      />
    )
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(onContinue).toHaveBeenLastCalledWith("studio")
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(onBack).toHaveBeenCalled()
  })
})
