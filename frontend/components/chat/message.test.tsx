/** @vitest-environment jsdom */
import { afterEach, describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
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
import { pictureHandles } from "@/lib/chat/picture-handles"
import type { ChatMessageView } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import {
  makeChatAsset,
  makeChatMessageView,
  makeGalleryItem,
} from "@/test/fixtures"
import {
  FAILED_FALLBACK,
  INTERRUPTED_FALLBACK,
  Message,
  STOPPED_LINE,
} from "./message"

const initial = useStudioStore.getState()

/** Render `view` as part of the branch `messages` (default: just itself). */
function renderMessage(
  view: ChatMessageView,
  messages: ChatMessageView[] = [view]
) {
  return render(
    <main>
      {messages.map((m) => (
        <Message
          key={m.message.id}
          view={m}
          handles={pictureHandles(messages)}
        />
      ))}
    </main>
  )
}

afterEach(() => {
  useStudioStore.setState(initial, true)
})

describe("chat message", () => {
  it("shows the user's words and the pictures they sent", async () => {
    renderMessage(
      makeChatMessageView({ id: "u1", role: "user", content: "Make it red" }, [
        makeChatAsset({ role: "input" }),
      ])
    )
    expect(screen.getByText("Make it red")).toBeInTheDocument()
    expect(screen.getByRole("img", { name: "Sent by you" })).toHaveAttribute(
      "src",
      "asset://C:/gallery/g1.png"
    )
    await expectNoAxeViolations()
  })

  it("shows a reply's pictures large, and no masks", () => {
    renderMessage(
      makeChatMessageView({ content: "Here is your fox." }, [
        makeChatAsset({ idx: 0 }),
        makeChatAsset({
          idx: 1,
          role: "change_mask",
          galleryItem: null,
          path: "C:/m.png",
        }),
      ])
    )
    const pictures = screen.getAllByRole("img", { name: "Made in this chat" })
    expect(pictures).toHaveLength(1)
    expect(pictures[0]).toHaveClass("w-full")
    expect(screen.getByText("Here is your fox.")).toHaveClass("text-sm")
  })

  it("shows a placeholder for a picture that was deleted", () => {
    renderMessage(
      makeChatMessageView({}, [
        makeChatAsset({ galleryItem: null, deleted: true }),
      ])
    )
    expect(screen.getByText("This picture was deleted.")).toBeInTheDocument()
    expect(screen.queryByRole("img")).not.toBeInTheDocument()
  })

  it("renders img_2 in reply text as a thumbnail, not text", async () => {
    const fox = makeGalleryItem({
      id: "fox",
      path: "C:/gallery/fox.png",
      thumbnailPath: "C:/thumbs/fox.webp",
    })
    const cat = makeGalleryItem({ id: "cat", path: "C:/gallery/cat.png" })
    const first = makeChatMessageView({ id: "m1" }, [
      makeChatAsset({ galleryItem: fox }),
    ])
    const second = makeChatMessageView({ id: "m2" }, [
      makeChatAsset({ galleryItem: cat }),
    ])
    const reply = makeChatMessageView({
      id: "m3",
      content: "I changed img_2 and kept img_9.",
    })
    renderMessage(reply, [first, second, reply])

    expect(screen.queryByText(/img_\d/)).not.toBeInTheDocument()
    const jump = screen.getByRole("button", { name: "Show picture 2" })
    expect(jump.querySelector("img")).toHaveAttribute(
      "src",
      "asset://C:/gallery/cat.png"
    )
    // A handle that names no picture still never shows as raw text.
    expect(screen.getByText("a picture")).toBeInTheDocument()

    const target = document.getElementById("chat-picture-m2-0")!
    target.scrollIntoView = vi.fn()
    await userEvent.click(jump)
    expect(target.scrollIntoView).toHaveBeenCalled()
    await expectNoAxeViolations()
  })

  it.each([
    [{ status: "cancelled" as const }, STOPPED_LINE],
    [{ status: "interrupted" as const }, INTERRUPTED_FALLBACK],
    [
      {
        status: "interrupted" as const,
        error: "This turn was interrupted when the app closed.",
      },
      "This turn was interrupted when the app closed.",
    ],
    [{ status: "failed" as const }, FAILED_FALLBACK],
    [
      {
        status: "failed" as const,
        error: "That was blocked by a safety check.",
      },
      "That was blocked by a safety check.",
    ],
  ])("ends a turn that didn't finish with its plain line (%o)", (msg, line) => {
    renderMessage(makeChatMessageView(msg))
    expect(screen.getByText(line)).toBeInTheDocument()
    expect(screen.queryByRole("status")).not.toBeInTheDocument()
  })

  it("shows the status line only while the turn runs", () => {
    const { unmount } = renderMessage(
      makeChatMessageView({ status: "running" })
    )
    expect(screen.getByRole("status")).toHaveTextContent("Getting ready…")
    unmount()
    renderMessage(makeChatMessageView({ status: "done", content: "Done." }))
    expect(screen.queryByRole("status")).not.toBeInTheDocument()
  })
})
