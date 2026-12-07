/** @vitest-environment jsdom */
import { afterEach, describe, expect, it, vi } from "vitest"
import { render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock()
})

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => {
    const actual =
      await importOriginal<
        typeof import("@/components/studio/slices/session-persist")
      >()
    return { ...actual, bindSessionPersist: vi.fn() }
  }
)

import { useStudioStore } from "@/components/studio/store"
import type { ChatMessageView } from "@/lib/host"
import {
  makeChatAsset,
  makeChatMessageView,
  makeChatThread,
  makeChatThreadView,
} from "@/test/fixtures"
import { Message } from "./message"

const initial = useStudioStore.getState()

/** `view` as the second of two versions of its message. */
function secondVersion(view: ChatMessageView): ChatMessageView {
  return {
    ...view,
    siblingIndex: 1,
    siblingCount: 2,
    siblingIds: ["older", view.message.id],
  }
}

/** Render the branch `messages` as the open thread shows it. */
function renderBranch(messages: ChatMessageView[]) {
  useStudioStore.setState({
    activeChatThreadId: "t1",
    chatThreadView: makeChatThreadView(makeChatThread(), messages),
  })
  render(
    <main>
      {messages.map((m) => (
        <Message key={m.message.id} view={m} handles={new Map()} />
      ))}
    </main>
  )
}

afterEach(() => {
  useStudioStore.setState(initial, true)
})

describe("message actions", () => {
  it("waits while a turn runs, so the running reply and its Stop stay on screen", () => {
    renderBranch([
      secondVersion(
        makeChatMessageView({ id: "u1", role: "user", content: "a fox" })
      ),
      secondVersion(
        makeChatMessageView({ id: "m1", parentId: "u1", status: "running" })
      ),
    ])
    const mine = screen.getByRole("article", { name: "Your message" })
    expect(
      within(mine).getByRole("button", { name: "Previous version" })
    ).toBeDisabled()
    // Buttons with a tooltip stay focusable when disabled, so the tooltip still shows.
    for (const name of ["Edit message", "Delete this version"]) {
      expect(within(mine).getByRole("button", { name })).toHaveAttribute(
        "aria-disabled",
        "true"
      )
    }
    // A reply still being written can't be retried yet.
    const reply = screen.getByRole("article", { name: "Reply" })
    expect(
      within(reply).queryByRole("button", { name: "Retry" })
    ).not.toBeInTheDocument()
  })

  it("offers Continue from here on a reply's pictures, but not a deleted one", async () => {
    renderBranch([
      makeChatMessageView({ id: "m1" }, [
        makeChatAsset({ idx: 0 }),
        makeChatAsset({ idx: 1, galleryItem: null, deleted: true }),
      ]),
    ])
    // The deleted picture has no menu (and no Edit pill) to continue from.
    expect(
      screen.getAllByRole("button", { name: "More actions" })
    ).toHaveLength(1)
    expect(screen.getAllByRole("button", { name: "Edit" })).toHaveLength(1)
    await userEvent.click(screen.getByRole("button", { name: "More actions" }))
    expect(
      within(await screen.findByRole("menu")).getByRole("menuitemcheckbox", {
        name: "Continue from here",
      })
    ).toBeInTheDocument()
  })

  it("shows nothing under a finished reply with one version and a picture", () => {
    renderBranch([
      makeChatMessageView({ id: "m1" }, [makeChatAsset({ idx: 0 })]),
    ])
    const reply = screen.getByRole("article", { name: "Reply" })
    // Retry sits in the picture's row; nothing else waits on hover.
    expect(
      within(reply).getAllByRole("button", { name: "Retry" })
    ).toHaveLength(1)
    expect(
      within(reply).queryByRole("button", { name: "Delete this version" })
    ).not.toBeInTheDocument()
  })

  it("keeps Retry beside a reply without pictures", () => {
    renderBranch([makeChatMessageView({ id: "m1", content: "Hi!" })])
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument()
  })
})
