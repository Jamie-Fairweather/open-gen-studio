/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const { state, push } = vi.hoisted(() => ({
  state: {
    desktop: false,
    studioTab: "image",
    appMode: "studio" as "chat" | "studio",
    lastStudioPath: "/image",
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
// The real flag, as the app ships it, unless a test turns Chat off to check the old nav.
const chatOff = vi.hoisted(() => ({ value: false }))
vi.mock("@/lib/chat/flag", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/lib/chat/flag")>()
  return { ...real, chatEnabled: () => !chatOff.value && real.chatEnabled() }
})

import { memoryStorage } from "@/test/memory-storage"
import { StudioChrome } from "./studio-chrome"

describe("StudioChrome", () => {
  beforeEach(() => {
    cleanup()
    vi.clearAllMocks()
    state.unsavedEdits = false
    state.appMode = "studio"
    chatOff.value = false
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

  describe("Studio | Chat toggle", () => {
    function renderChrome() {
      return render(
        <StudioChrome>
          <span>kid</span>
        </StudioChrome>
      )
    }

    /** Runs `run` as a shipped build: no `ogs.chat` override in storage. */
    function asShipped(run: () => Promise<void> | void) {
      vi.stubGlobal("localStorage", memoryStorage())
      return Promise.resolve(run()).finally(() => vi.unstubAllGlobals())
    }

    beforeEach(() => {
      state.desktop = true
      state.studioTab = "image"
      state.appMode = "studio"
      state.lastStudioPath = "/image"
      state.downloadSnapshot = { active: null, paused: [], queued: [] }
    })

    it("shows with the flag as the app ships it, with no override set", () =>
      asShipped(() => {
        renderChrome()
        expect(
          screen.getByRole("tablist", { name: "Mode" })
        ).toBeInTheDocument()
      }))

    it("is hidden while Chat is off, and the nav stays Studio's", () => {
      // Even a store left in Chat mode shows nothing of it with the flag off.
      chatOff.value = true
      state.appMode = "chat"
      renderChrome()
      expect(
        screen.queryByRole("tablist", { name: "Mode" })
      ).not.toBeInTheDocument()
      expect(
        screen.queryByRole("link", { name: "Chat" })
      ).not.toBeInTheDocument()
      expect(screen.getByRole("link", { name: "Image" })).toBeInTheDocument()
      expect(screen.getByRole("link", { name: "Tools" })).toBeInTheDocument()
    })

    it("shows Studio's nav in Studio mode, with no Chat tab in it", () =>
      asShipped(() => {
        renderChrome()
        const toggle = screen.getByRole("tablist", { name: "Mode" })
        expect(
          within(toggle).getByRole("tab", { name: "Studio" })
        ).toHaveAttribute("aria-selected", "true")
        expect(
          within(toggle).getByRole("tab", { name: "Chat" })
        ).toHaveAttribute("aria-selected", "false")
        expect(screen.getByRole("link", { name: "Image" })).toBeInTheDocument()
        // Studio's nav is unchanged: Image, then every icon, and no Chat tab.
        expect(
          screen.getAllByRole("link").map((link) => link.getAttribute("href"))
        ).toEqual(["/image", "/tools", "/creator", "/downloads", "/settings"])
        expect(
          screen.queryByRole("link", { name: "Chat" })
        ).not.toBeInTheDocument()
      }))

    it("shows Chat, then the shared icons, in Chat mode", () =>
      asShipped(() => {
        state.studioTab = "chat"
        state.appMode = "chat"
        renderChrome()
        expect(screen.getByRole("tab", { name: "Chat" })).toHaveAttribute(
          "aria-selected",
          "true"
        )
        // The Chat item comes first, where Studio has Image; none of Studio's pages show.
        const links = screen.getAllByRole("link")
        expect(links.map((link) => link.getAttribute("href"))).toEqual([
          "/chat",
          "/downloads",
          "/settings",
        ])
        expect(links[0]).toHaveAccessibleName("Chat")
        expect(links[1]).toHaveAccessibleName("Downloads")
        expect(links[2]).toHaveAccessibleName("Settings")
        expect(screen.getByRole("link", { name: "Chat" })).toHaveAttribute(
          "aria-current",
          "page"
        )
        for (const name of ["Image", "Tools", "Creator"]) {
          expect(screen.queryByRole("link", { name })).not.toBeInTheDocument()
        }
      }))

    it("goes back to the chat from Settings with the Chat nav item", () =>
      asShipped(async () => {
        const user = userEvent.setup()
        state.studioTab = "settings"
        state.appMode = "chat"
        renderChrome()
        const chatLink = screen.getByRole("link", { name: "Chat" })
        expect(chatLink).not.toHaveAttribute("aria-current")
        await user.click(chatLink)
        // The Chat page opens the thread that was open last.
        expect(push).toHaveBeenCalledWith("/chat")
      }))

    it("goes back from a shared page with the mode already selected", () =>
      asShipped(async () => {
        const user = userEvent.setup()
        state.studioTab = "settings"
        state.appMode = "chat"
        const { unmount } = renderChrome()
        await user.click(screen.getByRole("tab", { name: "Chat" }))
        expect(push).toHaveBeenCalledWith("/chat")
        unmount()

        push.mockClear()
        state.studioTab = "downloads"
        state.appMode = "studio"
        state.lastStudioPath = "/tools/prompt-enhancer"
        renderChrome()
        await user.click(screen.getByRole("tab", { name: "Studio" }))
        expect(push).toHaveBeenCalledWith("/tools/prompt-enhancer")
      }))

    it("does nothing on the selected mode's own page", () =>
      asShipped(async () => {
        const user = userEvent.setup()
        state.studioTab = "chat"
        state.appMode = "chat"
        const { unmount } = renderChrome()
        await user.click(screen.getByRole("tab", { name: "Chat" }))
        unmount()

        state.studioTab = "image"
        state.appMode = "studio"
        renderChrome()
        await user.click(screen.getByRole("tab", { name: "Studio" }))
        expect(push).not.toHaveBeenCalled()
      }))

    it("keeps the mode it came from on a shared page", () =>
      asShipped(() => {
        state.studioTab = "settings"
        state.appMode = "chat"
        renderChrome()
        expect(screen.getByRole("tab", { name: "Chat" })).toHaveAttribute(
          "aria-selected",
          "true"
        )
        expect(
          screen.queryByRole("link", { name: "Image" })
        ).not.toBeInTheDocument()
      }))

    it("switches to Chat, and back to the last Studio page used", () =>
      asShipped(async () => {
        const user = userEvent.setup()
        const { unmount } = renderChrome()
        await user.click(screen.getByRole("tab", { name: "Chat" }))
        expect(push).toHaveBeenCalledWith("/chat")
        unmount()

        push.mockClear()
        state.studioTab = "chat"
        state.appMode = "chat"
        state.lastStudioPath = "/tools/prompt-enhancer"
        renderChrome()
        await user.click(screen.getByRole("tab", { name: "Studio" }))
        expect(push).toHaveBeenCalledWith("/tools/prompt-enhancer")
      }))

    it("switches from the keyboard", () =>
      asShipped(async () => {
        const user = userEvent.setup()
        renderChrome()
        screen.getByRole("tab", { name: "Studio" }).focus()
        await user.keyboard("{ArrowLeft}")
        expect(screen.getByRole("tab", { name: "Chat" })).toHaveFocus()
        // Moving focus doesn't switch; Enter does.
        expect(push).not.toHaveBeenCalled()
        await user.keyboard("{Enter}")
        expect(push).toHaveBeenCalledWith("/chat")
      }))

    it("asks before a switch drops unsaved edits", () =>
      asShipped(async () => {
        const user = userEvent.setup()
        state.studioTab = "creator"
        state.lastStudioPath = "/creator"
        state.unsavedEdits = true
        renderChrome()
        await user.click(screen.getByRole("tab", { name: "Chat" }))
        expect(push).not.toHaveBeenCalled()
        await user.click(await screen.findByRole("button", { name: "Discard" }))
        expect(state.setUnsavedEdits).toHaveBeenCalledWith(false)
        expect(push).toHaveBeenCalledWith("/chat")
      }))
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
