/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { CommercialUse } from "@/lib/host"
import { makeLicense } from "@/test/fixtures"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({ openExternalUrl: vi.fn(async () => {}) })
})

import { openExternalUrl } from "@/lib/host"
import { LicenseBadge, LicenseLine, LicenseNote } from "./license-info"

describe("license info", () => {
  it("badges each commercial-use value the way Blueprint cards do", () => {
    const cases: [CommercialUse, string | null][] = [
      ["yes", null],
      ["no", "Non-commercial"],
      ["revenueCap", "Revenue cap"],
      ["unclear", "Check license"],
    ]
    for (const [commercialUse, label] of cases) {
      const license = makeLicense({ commercialUse, name: `${commercialUse} L` })
      const badge = render(<LicenseBadge license={license} />)
      const note = render(<LicenseNote license={license} />)
      if (label) {
        expect(badge.container.textContent, commercialUse).toBe(label)
        expect(note.container.textContent, commercialUse).toContain(label)
      } else {
        // Plainly commercial-OK: no badge, but the license is still named.
        expect(badge.container.textContent, commercialUse).toBe("")
        expect(note.container.textContent).not.toMatch(
          /Non-commercial|Revenue cap|Check license/
        )
      }
      expect(note.container.textContent).toContain(`${commercialUse} L`)
      badge.unmount()
      note.unmount()
    }
  })

  it("names the license as a link to it, with the terms", async () => {
    const user = userEvent.setup()
    render(
      <LicenseLine
        license={makeLicense({
          name: "CC BY-NC-SA 4.0",
          url: "https://creativecommons.org/licenses/by-nc-sa/4.0/",
          terms: "Non-commercial use only.",
        })}
      />
    )
    expect(screen.getByText(/Non-commercial use only\./)).toBeTruthy()
    await user.click(
      screen.getByRole("button", { name: "Open the CC BY-NC-SA 4.0 license" })
    )
    expect(openExternalUrl).toHaveBeenCalledWith(
      "https://creativecommons.org/licenses/by-nc-sa/4.0/"
    )
  })

  it("shows nothing for a model without a license (a Mine pack)", () => {
    for (const license of [null, undefined]) {
      expect(
        render(<LicenseNote license={license} />).container.textContent
      ).toBe("")
      expect(
        render(<LicenseLine license={license} />).container.textContent
      ).toBe("")
      expect(
        render(<LicenseBadge license={license} />).container.textContent
      ).toBe("")
    }
  })
})
