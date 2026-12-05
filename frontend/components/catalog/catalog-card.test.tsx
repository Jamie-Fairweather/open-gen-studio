/** @vitest-environment jsdom */
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { ImageIcon } from "lucide-react"
import { describe, expect, it, vi } from "vitest"
import { TooltipProvider } from "@/components/ui/tooltip"
import {
  CatalogBadge,
  CatalogCardActions,
  CatalogCardPicture,
  catalogCardClassName,
} from "./catalog-card"

describe("catalogCardClassName", () => {
  it("marks only the selected card with lime", () => {
    expect(catalogCardClassName(true)).toContain("border-primary")
    expect(catalogCardClassName(false)).not.toContain("primary")
    expect(catalogCardClassName(false, "group")).toMatch(/\bgroup\b/)
  })
})

describe("CatalogCardPicture", () => {
  it("shows the thumbnail as a mouse shortcut hidden from screen readers", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const { container } = render(
      <CatalogCardPicture
        src="thumb.png"
        fallbackIcon={ImageIcon}
        onSelect={onSelect}
        badges={<CatalogBadge>Flux.1</CatalogBadge>}
      />
    )
    const img = container.querySelector("img")!
    expect(img).toHaveAttribute("src", "thumb.png")
    expect(img.closest("[aria-hidden]")).not.toBeNull()
    await user.click(img)
    expect(onSelect).toHaveBeenCalledTimes(1)
    // The badge stays readable, outside the hidden picture.
    expect(screen.getByText("Flux.1").closest("[aria-hidden]")).toBeNull()
  })

  it("puts a token fade behind the badges so they read on a bright thumbnail", () => {
    const { container } = render(
      <CatalogCardPicture
        src="thumb.png"
        fallbackIcon={ImageIcon}
        badges={<CatalogBadge>Official</CatalogBadge>}
      />
    )
    const row = container.querySelector('[data-slot="catalog-card-badges"]')
    expect(row).toHaveClass(
      "bg-linear-to-t",
      "from-background/85",
      "to-transparent"
    )
    expect(row).toContainElement(screen.getByText("Official"))
    expect(row?.className).not.toMatch(/zinc|black|white/)
  })

  it("has no fade when there are no badges", () => {
    const { container } = render(
      <CatalogCardPicture src="thumb.png" fallbackIcon={ImageIcon} />
    )
    expect(
      container.querySelector('[data-slot="catalog-card-badges"]')
    ).toBeNull()
  })

  it("falls back to an icon on a token gradient when there is no thumbnail", () => {
    const { container } = render(
      <CatalogCardPicture src={null} fallbackIcon={ImageIcon}>
        <span data-testid="mark" />
      </CatalogCardPicture>
    )
    expect(container.querySelector("img")).toBeNull()
    expect(container.querySelector("svg")).not.toBeNull()
    expect(container.innerHTML).toContain("from-muted")
    expect(container.innerHTML).not.toMatch(/zinc|black|white/)
    expect(screen.getByTestId("mark")).toBeInTheDocument()
  })
})

describe("CatalogBadge", () => {
  it("reads over any picture on a token scrim", () => {
    render(<CatalogBadge>Official</CatalogBadge>)
    expect(screen.getByText("Official")).toHaveClass(
      "bg-background/55",
      "text-foreground",
      "text-3xs"
    )
  })
})

describe("CatalogCardActions", () => {
  const base = {
    selectLabel: "Select",
    selectedLabel: "Selected",
    installingTooltip: "Downloading models",
    installTooltip: "Download models",
    uninstallTooltip: "Remove unused weight files",
    onSelect: () => {},
    onInstall: () => {},
    onRequestUninstall: () => {},
  }
  const actions = (state: {
    selected?: boolean
    installing?: boolean
    queued?: boolean
    installed?: boolean
  }) => (
    <TooltipProvider delay={0}>
      <CatalogCardActions
        {...base}
        selected={state.selected ?? false}
        installing={state.installing ?? false}
        queued={state.queued ?? false}
        installed={state.installed ?? false}
      />
    </TooltipProvider>
  )

  it("shows the one install action the pack is in", () => {
    const { rerender } = render(actions({}))
    expect(screen.getByRole("button", { name: "Select" })).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Install" })).toBeInTheDocument()

    rerender(actions({ installed: true, selected: true }))
    expect(screen.getByRole("button", { name: "Selected" })).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Uninstall" })
    ).toBeInTheDocument()

    rerender(actions({ queued: true }))
    expect(screen.getByRole("button", { name: "Queued" })).toHaveAttribute(
      "aria-disabled",
      "true"
    )
  })

  it("still says where a running download is, though its button is disabled", async () => {
    const user = userEvent.setup()
    render(actions({ installing: true }))
    const downloading = screen.getByRole("button", { name: /Downloading/ })
    expect(downloading).toHaveAttribute("aria-disabled", "true")
    await user.hover(downloading)
    expect(await screen.findByText("Downloading models")).toBeInTheDocument()
  })
})
