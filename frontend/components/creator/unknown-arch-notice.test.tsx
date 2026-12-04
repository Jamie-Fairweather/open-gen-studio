/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { expectNoAxeViolations } from "@/test/axe"
import { UnknownArchNotice } from "./unknown-arch-notice"

function renderNotice(props: { disabled?: boolean } = {}) {
  const onConvert = vi.fn()
  render(
    <UnknownArchNotice
      arch="hidream"
      name="Future pack"
      id="future"
      onConvert={onConvert}
      {...props}
    />
  )
  return onConvert
}

describe("UnknownArchNotice", () => {
  it("names the pack and its unknown family, with Convert off until a family is picked", async () => {
    renderNotice()
    expect(screen.getByText("Unknown model family")).toBeInTheDocument()
    expect(screen.getByText("Future pack")).toBeInTheDocument()
    expect(screen.getByText(/"hidream"/)).toBeInTheDocument()
    expect(
      screen.getByRole("combobox", { name: "Convert to" })
    ).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Convert…" })).toBeDisabled()
    await expectNoAxeViolations()
  })

  it("converts only after the warning is confirmed", async () => {
    const user = userEvent.setup()
    const onConvert = renderNotice()
    await user.click(screen.getByRole("combobox", { name: "Convert to" }))
    await user.click(await screen.findByRole("option", { name: "SDXL" }))
    await user.click(screen.getByRole("button", { name: "Convert…" }))

    expect(
      await screen.findByText("Convert Future pack to SDXL?")
    ).toBeInTheDocument()
    // Says what is kept, what is dropped, and that nothing is written yet.
    expect(
      screen.getByText(/other models and settings are dropped/)
    ).toBeTruthy()
    expect(
      screen.getByText(/Nothing changes on disk until you save/)
    ).toBeTruthy()
    await expectNoAxeViolations()

    await user.click(screen.getByRole("button", { name: "Cancel" }))
    expect(onConvert).not.toHaveBeenCalled()

    await user.click(screen.getByRole("button", { name: "Convert…" }))
    await user.click(await screen.findByRole("button", { name: "Convert" }))
    expect(onConvert).toHaveBeenCalledExactlyOnceWith("sdxl")
  })

  it("can't be used while the pack loads or saves", () => {
    renderNotice({ disabled: true })
    expect(screen.getByRole("combobox", { name: "Convert to" })).toBeDisabled()
    expect(screen.getByRole("button", { name: "Convert…" })).toBeDisabled()
  })
})
