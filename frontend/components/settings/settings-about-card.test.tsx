/** @vitest-environment jsdom */
import { render, screen, waitFor, within } from "@testing-library/react"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import {
  APP_LEGAL,
  APP_LEGAL_PRIVACY_URL,
  APP_LEGAL_TERMS_URL,
  APP_VERSION_FALLBACK,
} from "@/lib/legal"

const openExternalUrl = vi.hoisted(() => vi.fn(async () => {}))
const isTauri = vi.hoisted(() => vi.fn(() => false))
const notifyError = vi.hoisted(() => vi.fn())
const getVersion = vi.hoisted(() => vi.fn(async () => "9.9.9"))
const openLogsDir = vi.hoisted(() => vi.fn(async () => "C:/logs"))
const collectDiagnostics = vi.hoisted(() =>
  vi.fn(async () => "Open Gen Studio diagnostics")
)
const notifySuccess = vi.hoisted(() => vi.fn())

// Only the toast is mocked: Open logs and Copy diagnostics run for real here.
vi.mock("@/lib/host-error", async (importOriginal) => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return {
    ...(await importOriginal<typeof import("@/lib/host-error")>()),
    notifyHostError: createHostErrorMock().notifyHostError,
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    openExternalUrl,
    isTauri,
    openLogsDir,
    collectDiagnostics,
  })
})

vi.mock("@/lib/notify", () => ({
  notifyError,
  notify: vi.fn(),
  notifySuccess,
  notifyInfo: vi.fn(),
  notifyProgress: vi.fn(),
  notifyDismiss: vi.fn(),
}))

vi.mock("@tauri-apps/api/app", () => ({
  getVersion: () => getVersion(),
}))

import { SettingsAboutCard } from "./settings-about-card"

describe("SettingsAboutCard", () => {
  beforeEach(() => {
    openExternalUrl.mockReset().mockResolvedValue(undefined)
    isTauri.mockReset().mockReturnValue(false)
    notifyError.mockReset()
    getVersion.mockReset().mockResolvedValue("9.9.9")
    openLogsDir.mockReset().mockResolvedValue("C:/logs")
  })

  it("shows product, version, license, and opens legal links", async () => {
    const user = userEvent.setup()
    render(<SettingsAboutCard />)

    expect(screen.getByText("About")).toBeTruthy()
    await waitFor(() => {
      expect(
        screen.getByText(`${APP_LEGAL.name} · v${APP_VERSION_FALLBACK}`)
      ).toBeTruthy()
    })
    expect(
      screen.getByText(
        `© ${APP_LEGAL.operator}. Licensed under ${APP_LEGAL.licenseName}.`
      )
    ).toBeTruthy()

    await user.click(screen.getByRole("button", { name: "Privacy Policy" }))
    expect(openExternalUrl).toHaveBeenCalledWith(APP_LEGAL_PRIVACY_URL)

    await user.click(screen.getByRole("button", { name: "Terms of Use" }))
    expect(openExternalUrl).toHaveBeenCalledWith(APP_LEGAL_TERMS_URL)

    await user.click(screen.getByRole("button", { name: "License" }))
    expect(openExternalUrl).toHaveBeenCalledWith(APP_LEGAL.licenseUrl)

    await user.click(screen.getByRole("button", { name: "GitHub" }))
    expect(openExternalUrl).toHaveBeenCalledWith(APP_LEGAL.githubUrl)
  })

  it("lists the image safety check's model and its license from the host", async () => {
    const user = userEvent.setup()
    render(<SettingsAboutCard />)

    const link = await screen.findByRole("button", {
      name: "Open the Apache-2.0 license",
    })
    expect(screen.getByText(/image safety check uses Falconsai/)).toBeTruthy()
    await user.click(link)
    expect(openExternalUrl).toHaveBeenCalledWith(
      "https://www.apache.org/licenses/LICENSE-2.0"
    )
  })

  it("shows Krea 2's license notice word for word, with a link to read more", async () => {
    const user = userEvent.setup()
    render(<SettingsAboutCard />)

    expect(
      screen.getByText(
        "Krea 2 is licensed under the Krea 2 Community License Agreement. For more information, visit https://krea.ai/krea-2-licensing."
      )
    ).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Krea 2 licensing" }))
    expect(openExternalUrl).toHaveBeenCalledWith(
      "https://krea.ai/krea-2-licensing"
    )
  })

  it("lists where to report a problem with a model, and copies Krea's address", async () => {
    const user = userEvent.setup()
    const writeText = vi.fn(async () => {})
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    })
    render(<SettingsAboutCard />)

    const section = screen.getByRole("region", {
      name: "Report a problem with a model",
    })
    const makers = within(section).getByRole("list", { name: "Model makers" })
    expect(makers.textContent).toContain("Krea 2: safety@krea.ai")

    await user.click(
      within(section).getByRole("button", {
        name: "Copy Krea 2 report address",
      })
    )
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith("safety@krea.ai")
    )
    expect(notifySuccess).toHaveBeenCalledWith("Copied")
  })

  it("points to the authorities for child abuse images", async () => {
    const user = userEvent.setup()
    render(<SettingsAboutCard />)

    expect(
      screen.getByText(/report them to the police or to a hotline/)
    ).toBeTruthy()
    await user.click(
      screen.getByRole("button", { name: "NCMEC CyberTipline (US)" })
    )
    expect(openExternalUrl).toHaveBeenCalledWith("https://report.cybertip.org/")
    await user.click(
      screen.getByRole("button", { name: "Internet Watch Foundation (UK)" })
    )
    expect(openExternalUrl).toHaveBeenCalledWith("https://report.iwf.org.uk/")
  })

  it("uses Tauri getVersion when running in the desktop shell", async () => {
    isTauri.mockReturnValue(true)
    render(<SettingsAboutCard />)

    await waitFor(() => {
      expect(screen.getByText(`${APP_LEGAL.name} · v9.9.9`)).toBeTruthy()
    })
    expect(getVersion).toHaveBeenCalled()
  })

  it("falls back when Tauri getVersion fails", async () => {
    isTauri.mockReturnValue(true)
    getVersion.mockRejectedValueOnce(new Error("no ipc"))
    render(<SettingsAboutCard />)

    await waitFor(() => {
      expect(
        screen.getByText(`${APP_LEGAL.name} · v${APP_VERSION_FALLBACK}`)
      ).toBeTruthy()
    })
  })

  it("ignores a late Tauri version if unmounted", async () => {
    isTauri.mockReturnValue(true)
    let resolveVersion!: (value: string) => void
    getVersion.mockImplementationOnce(
      () =>
        new Promise<string>((resolve) => {
          resolveVersion = resolve
        })
    )
    const { unmount } = render(<SettingsAboutCard />)
    await waitFor(() => expect(getVersion).toHaveBeenCalled())
    expect(screen.queryByText(/· v/)).toBeNull()
    unmount()
    resolveVersion("1.2.3")
    await Promise.resolve()
    expect(screen.queryByText(`${APP_LEGAL.name} · v1.2.3`)).toBeNull()
  })

  it("notifies when the browser cannot open", async () => {
    const user = userEvent.setup()
    openExternalUrl.mockRejectedValueOnce(new Error("blocked"))
    render(<SettingsAboutCard />)

    await user.click(screen.getByRole("button", { name: "Privacy Policy" }))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("blocked"),
      "Could not open browser"
    )
  })

  it("stringifies non-Error open failures", async () => {
    const user = userEvent.setup()
    openExternalUrl.mockRejectedValueOnce("nope")
    render(<SettingsAboutCard />)

    await user.click(screen.getByRole("button", { name: "License" }))
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("nope"),
      "Could not open browser"
    )
  })

  it("hides Open logs folder outside the desktop app", () => {
    render(<SettingsAboutCard />)
    expect(
      screen.queryByRole("button", { name: "Open logs folder" })
    ).toBeNull()
  })

  it("opens the logs folder in the desktop app", async () => {
    const user = userEvent.setup()
    isTauri.mockReturnValue(true)
    render(<SettingsAboutCard />)

    await user.click(screen.getByRole("button", { name: "Open logs folder" }))
    expect(openLogsDir).toHaveBeenCalledTimes(1)
    expect(notifyError).not.toHaveBeenCalled()
  })

  it("notifies when the logs folder cannot open", async () => {
    const user = userEvent.setup()
    isTauri.mockReturnValue(true)
    openLogsDir.mockRejectedValueOnce(new Error("no explorer"))
    render(<SettingsAboutCard />)

    await user.click(screen.getByRole("button", { name: "Open logs folder" }))
    expect(notifyError).toHaveBeenCalledWith(
      "no explorer",
      "Could not open logs folder"
    )
  })

  it("copies diagnostics for a bug report", async () => {
    const user = userEvent.setup()
    isTauri.mockReturnValue(true)
    const writeText = vi.fn(async () => {})
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    })
    render(<SettingsAboutCard />)

    await user.click(screen.getByRole("button", { name: "Copy diagnostics" }))
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith("Open Gen Studio diagnostics")
    )
    expect(collectDiagnostics).toHaveBeenCalledTimes(1)
    expect(notifySuccess).toHaveBeenCalledWith(
      "Diagnostics copied",
      expect.any(String)
    )
  })
})
