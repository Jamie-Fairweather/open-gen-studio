/** @vitest-environment jsdom */
import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import { expectNoAxeViolations } from "@/test/axe"
import { SettingsGalleryCard } from "./settings-gallery-card"

describe("SettingsGalleryCard", () => {
  it("rescans once per press and can't be pressed again while it runs", async () => {
    let finish!: () => void
    const onRescan = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve
        })
    )
    const { container } = render(<SettingsGalleryCard onRescan={onRescan} />)
    await expectNoAxeViolations(container)

    await userEvent.click(
      screen.getByRole("button", { name: "Rescan gallery folder" })
    )
    expect(onRescan).toHaveBeenCalledTimes(1)
    const busy = screen.getByRole("button", { name: "Scanning…" })
    expect(busy).toBeDisabled()

    finish()
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Rescan gallery folder" })
      ).toBeEnabled()
    )
  })
})
