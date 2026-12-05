/** @vitest-environment jsdom */
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import { expectNoAxeViolations } from "@/test/axe"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock()
})
vi.mock("@/lib/notify", () => ({ notify: vi.fn(), notifyDismiss: vi.fn() }))

import * as hostModule from "@/lib/host"
import {
  closeUpdateDialog,
  getUpdaterSnapshot,
  resetUpdater,
} from "@/lib/updater"
import { SettingsUpdates } from "./settings-updates"

const host$ = vi.mocked(hostModule)

beforeEach(() => {
  vi.clearAllMocks()
  resetUpdater()
  host$.getUpdateChannel.mockResolvedValue("direct")
  host$.checkForUpdate.mockResolvedValue(null)
})

describe("SettingsUpdates", () => {
  it("a Store install says the Store updates it, with no check button", async () => {
    host$.getUpdateChannel.mockResolvedValue("store")
    render(<SettingsUpdates />)
    expect(
      await screen.findByText("The Microsoft Store keeps this copy up to date.")
    ).toBeTruthy()
    expect(
      screen.queryByRole("button", { name: "Check for updates" })
    ).toBeNull()
  })

  it("a dev build says it doesn't check", async () => {
    host$.getUpdateChannel.mockResolvedValue("dev")
    render(<SettingsUpdates />)
    expect(
      await screen.findByText(/dev build, so it doesn't check for updates/)
    ).toBeTruthy()
    expect(
      screen.queryByRole("button", { name: "Check for updates" })
    ).toBeNull()
  })

  it("a release candidate says it's a test build that doesn't check", async () => {
    host$.getUpdateChannel.mockResolvedValue("prerelease")
    render(<SettingsUpdates />)
    expect(
      await screen.findByText(
        /test build \(a release candidate\), so it doesn't check for updates/
      )
    ).toBeTruthy()
    expect(
      screen.queryByRole("button", { name: "Check for updates" })
    ).toBeNull()
  })

  it("Check for updates says when this is the newest version", async () => {
    const user = userEvent.setup()
    render(<SettingsUpdates />)
    await user.click(
      await screen.findByRole("button", { name: "Check for updates" })
    )
    expect(await screen.findByText("You have the newest version.")).toBeTruthy()
    await expectNoAxeViolations()
  })

  it("Check for updates opens the update and can show it again", async () => {
    const user = userEvent.setup()
    host$.checkForUpdate.mockResolvedValue({
      version: "0.3.0",
      currentVersion: "0.2.2",
      notes: "",
    })
    render(<SettingsUpdates />)
    await user.click(
      await screen.findByRole("button", { name: "Check for updates" })
    )
    expect(await screen.findByText("Version 0.3.0 is available.")).toBeTruthy()
    expect(getUpdaterSnapshot().dialogOpen).toBe(true)
  })

  it("See what's new reopens the dialog", async () => {
    const user = userEvent.setup()
    host$.checkForUpdate.mockResolvedValue({
      version: "0.3.0",
      currentVersion: "0.2.2",
      notes: "",
    })
    render(<SettingsUpdates />)
    await user.click(
      await screen.findByRole("button", { name: "Check for updates" })
    )
    await screen.findByText("Version 0.3.0 is available.")
    closeUpdateDialog()
    expect(getUpdaterSnapshot().dialogOpen).toBe(false)
    await user.click(screen.getByRole("button", { name: "See what's new" }))
    expect(getUpdaterSnapshot().dialogOpen).toBe(true)
  })

  it("shows a failed check in place, in plain words", async () => {
    const user = userEvent.setup()
    host$.checkForUpdate.mockRejectedValue(
      "The update server couldn't be reached. Check your internet connection and try again."
    )
    render(<SettingsUpdates />)
    await user.click(
      await screen.findByRole("button", { name: "Check for updates" })
    )
    expect(await screen.findByText("Couldn't check for updates")).toBeTruthy()
    expect(
      screen.getByRole("button", { name: "Copy diagnostics" })
    ).toBeTruthy()
  })
})
