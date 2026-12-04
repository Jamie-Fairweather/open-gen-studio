/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { expectNoAxeViolations } from "@/test/axe"
import { InstalledNode } from "./installed-node"

describe("InstalledNode", () => {
  it("asks before it uninstalls, and does nothing on Cancel", async () => {
    const onUninstall = vi.fn(async () => {})
    const { container } = render(
      <InstalledNode
        name="IP-Adapter node"
        description="The next Generate with a style reference installs it again."
        onUninstall={onUninstall}
      />
    )
    expect(screen.getByText("IP-Adapter node")).toBeInTheDocument()
    await expectNoAxeViolations(container)

    await userEvent.click(
      screen.getByRole("button", { name: "Uninstall IP-Adapter node" })
    )
    expect(
      await screen.findByText(
        "The next Generate with a style reference installs it again."
      )
    ).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }))
    expect(onUninstall).not.toHaveBeenCalled()

    await userEvent.click(
      screen.getByRole("button", { name: "Uninstall IP-Adapter node" })
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Uninstall" })
    )
    expect(onUninstall).toHaveBeenCalledTimes(1)
  })

  it("can't be pressed while the panel is disabled", () => {
    render(
      <InstalledNode
        name="ControlNet preprocessors"
        description="x"
        onUninstall={vi.fn(async () => {})}
        disabled
      />
    )
    expect(
      screen.getByRole("button", { name: "Uninstall ControlNet preprocessors" })
    ).toBeDisabled()
  })
})
