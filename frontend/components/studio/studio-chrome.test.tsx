/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { cleanup, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const { state, push } = vi.hoisted(() => ({
  state: {
    desktop: false,
    studioTab: "image",
    downloadSnapshot: {
      active: null as unknown,
      paused: [] as unknown[],
      queued: [] as unknown[],
    },
    unsavedEdits: false,
    setUnsavedEdits: vi.fn(),
  },
  push: vi.fn(),
}))

vi.mock("./store", () => ({
  useStudioStore: (sel: (s: typeof state) => unknown) => sel(state),
}))
vi.mock("./studio-dialogs", () => ({
  StudioDialogs: () => <div>dialogs</div>,
}))
vi.mock("@/components/jobs/job-queue-rail", () => ({
  JobQueueRail: () => <div>queue</div>,
}))
vi.mock("@/components/studio/runtime-start-banner", () => ({
  RuntimeStartBanner: () => <div>start-banner</div>,
}))
vi.mock("next/navigation", () => ({
  useRouter: () => ({ push }),
}))
vi.mock("@/components/shell", async () => ({
  DiscardChangesDialog: (
    await import("@/components/shell/discard-changes-dialog")
  ).DiscardChangesDialog,
  Titlebar: ({
    children,
    leading,
  }: {
    children: React.ReactNode
    leading: React.ReactNode
  }) => (
    <div>
      {leading}
      {children}
    </div>
  ),
}))
// Mirrors next/link: `onNavigate` may cancel a client-side navigation.
vi.mock("next/link", () => ({
  default: ({
    children,
    href,
    onNavigate,
    ...rest
  }: React.AnchorHTMLAttributes<HTMLAnchorElement> & {
    children: React.ReactNode
    href: string
    onNavigate?: (e: { preventDefault: () => void }) => void
  }) => (
    <a
      {...rest}
      href={href}
      onClick={(e) => {
        e.preventDefault()
        let cancelled = false
        onNavigate?.({ preventDefault: () => (cancelled = true) })
        if (!cancelled) push(href)
      }}
    >
      {children}
    </a>
  ),
}))

import { CHAT_FLAG_KEY } from "@/lib/chat/flag"
import { memoryStorage } from "@/test/memory-storage"
import { StudioChrome } from "./studio-chrome"

describe("StudioChrome", () => {
  beforeEach(() => {
    cleanup()
    vi.clearAllMocks()
    state.unsavedEdits = false
  })

  it("web gate and desktop chrome with download dot", () => {
    state.desktop = false
    const { rerender } = render(
      <StudioChrome>
        <span>kid</span>
      </StudioChrome>
    )
    expect(screen.getByText(/Tauri desktop shell/i)).toBeInTheDocument()

    state.desktop = true
    state.studioTab = "image"
    state.downloadSnapshot = {
      active: null,
      paused: [],
      queued: [{ id: "q1" }],
    }
    rerender(
      <StudioChrome>
        <span>kid</span>
      </StudioChrome>
    )
    // The dot's meaning is part of the Downloads link's name, not a label on a bare span.
    expect(
      screen.getByRole("link", { name: "Downloads (download in progress)" })
    ).toBeInTheDocument()
    // The open media tab says so to screen readers, not just with its underline.
    expect(screen.getByRole("link", { name: "Image" })).toHaveAttribute(
      "aria-current",
      "page"
    )
    // Video and Audio can't generate yet, so they get no tab.
    expect(
      screen.queryByRole("link", { name: "Video" })
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("link", { name: "Audio" })
    ).not.toBeInTheDocument()

    // A paused download still waits on the user, so the dot stays.
    state.downloadSnapshot = {
      active: null,
      paused: [{ id: "p1" }],
      queued: [],
    }
    rerender(
      <StudioChrome>
        <span>kid</span>
      </StudioChrome>
    )
    expect(
      screen.getByRole("link", { name: "Downloads (download in progress)" })
    ).toBeInTheDocument()

    state.downloadSnapshot = { active: null, paused: [], queued: [] }
    rerender(
      <StudioChrome>
        <span>kid</span>
      </StudioChrome>
    )
    expect(screen.getByRole("link", { name: "Downloads" })).toBeInTheDocument()

    state.studioTab = "tools"
    state.downloadSnapshot = {
      active: { id: "d1" },
      paused: [],
      queued: [],
    }
    rerender(
      <StudioChrome>
        <span>kid</span>
      </StudioChrome>
    )
    expect(screen.getByText("kid")).toBeInTheDocument()
    expect(document.querySelector('a[href="/settings"]')).toBeTruthy()

    state.studioTab = "settings"
    rerender(
      <StudioChrome>
        <span>kid</span>
      </StudioChrome>
    )
    expect(document.querySelector('a[href="/settings"]')).toBeTruthy()
    expect(screen.getByText("dialogs")).toBeInTheDocument()
    expect(screen.getByText("queue")).toBeInTheDocument()
    expect(screen.getByText("start-banner")).toBeInTheDocument()
  })

  it("shows the Chat tab first only while Chat is on", () => {
    state.desktop = true
    state.studioTab = "image"
    state.downloadSnapshot = { active: null, paused: [], queued: [] }
    render(
      <StudioChrome>
        <span>kid</span>
      </StudioChrome>
    )
    // The flag ships off: Image mode's nav is unchanged.
    expect(screen.queryByRole("link", { name: "Chat" })).not.toBeInTheDocument()

    cleanup()
    const storage = memoryStorage()
    storage.setItem(CHAT_FLAG_KEY, "1")
    vi.stubGlobal("localStorage", storage)
    try {
      state.studioTab = "chat"
      render(
        <StudioChrome>
          <span>kid</span>
        </StudioChrome>
      )
      const chat = screen.getByRole("link", { name: "Chat" })
      expect(chat).toHaveAttribute("href", "/chat")
      expect(chat).toHaveAttribute("aria-current", "page")
      // First in the nav, before Image.
      const links = screen.getAllByRole("link")
      expect(links.indexOf(chat)).toBeLessThan(
        links.indexOf(screen.getByRole("link", { name: "Image" }))
      )
      expect(links[0]).toBe(chat)
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it("asks before a tab switch drops unsaved edits", async () => {
    state.desktop = true
    state.studioTab = "creator"
    state.downloadSnapshot = { active: null, paused: [], queued: [] }

    render(
      <StudioChrome>
        <span>kid</span>
      </StudioChrome>
    )
    await userEvent.click(screen.getByText("Image"))
    expect(push).toHaveBeenCalledWith("/image")
    expect(screen.queryByText("Discard changes?")).not.toBeInTheDocument()

    push.mockClear()
    state.unsavedEdits = true
    cleanup()
    render(
      <StudioChrome>
        <span>kid</span>
      </StudioChrome>
    )
    await userEvent.click(screen.getByText("Image"))
    expect(push).not.toHaveBeenCalled()
    expect(await screen.findByText("Discard changes?")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Keep editing" }))
    await waitFor(() =>
      expect(screen.queryByText("Discard changes?")).not.toBeInTheDocument()
    )
    expect(push).not.toHaveBeenCalled()

    await userEvent.click(document.querySelector('a[href="/settings"]')!)
    await userEvent.click(
      await screen.findByRole("button", { name: "Discard" })
    )
    expect(state.setUnsavedEdits).toHaveBeenCalledWith(false)
    expect(push).toHaveBeenCalledWith("/settings")
  })
})
