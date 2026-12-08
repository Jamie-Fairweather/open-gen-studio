/** @vitest-environment jsdom */
import { afterEach, describe, expect, it, vi } from "vitest"
import { render, screen, waitFor, within } from "@testing-library/react"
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
  makeChatThread,
  makeChatThreadView,
  makeGalleryItem,
} from "@/test/fixtures"
import {
  FAILED_FALLBACK,
  INTERRUPTED_FALLBACK,
  Message,
  replyCopyText,
  STOPPED_LINE,
} from "./message"
import { ChatPictureViewer } from "./picture-viewer"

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

  it("shows a reply's picture at a modest size, shape kept, and no masks", () => {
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
    // At most 45% of the window's height and its column's width, never cropped.
    expect(pictures[0]).toHaveClass(
      "max-h-[45vh]",
      "max-w-full",
      "h-auto",
      "w-auto",
      "object-contain",
      "rounded-xl"
    )
    expect(pictures[0]).not.toHaveClass("w-full")
    // The column is at most 480 px wide.
    const column = pictures[0]!.closest('[data-slot="reply-pictures"]')
    expect(column).toHaveClass("max-w-120")
    expect(column).not.toHaveClass("grid")
    expect(screen.getByText("Here is your fox.")).toHaveClass("text-sm")
  })

  it("puts several pictures of a reply side by side", () => {
    renderMessage(
      makeChatMessageView({}, [
        makeChatAsset({ idx: 0 }),
        makeChatAsset({
          idx: 1,
          galleryItem: makeGalleryItem({ id: "g2", path: "C:/gallery/g2.png" }),
        }),
      ])
    )
    const pictures = screen.getAllByRole("img", { name: "Made in this chat" })
    expect(pictures).toHaveLength(2)
    const column = pictures[0]!.closest('[data-slot="reply-pictures"]')
    expect(column).toHaveClass("max-w-120", "grid", "grid-cols-2")
    expect(column).toContainElement(pictures[1]!)
    // Retry redoes the whole reply: once, under the last picture.
    expect(screen.getAllByRole("button", { name: "Retry" })).toHaveLength(1)
  })

  it("keeps pictures the user sent small, on their side", () => {
    renderMessage(
      makeChatMessageView({ id: "u1", role: "user", content: "Like this" }, [
        makeChatAsset({ role: "input" }),
      ])
    )
    expect(screen.getByRole("img", { name: "Sent by you" })).toHaveClass(
      "max-h-48",
      "object-contain"
    )
    expect(
      screen.queryByRole("group", { name: "Picture actions" })
    ).not.toBeInTheDocument()
  })

  it("opens a picture large in the viewer when clicked", async () => {
    const fox = makeChatMessageView({ id: "m1" }, [makeChatAsset({ idx: 0 })])
    const cat = makeChatMessageView({ id: "m2" }, [
      makeChatAsset({
        idx: 0,
        galleryItem: makeGalleryItem({ id: "cat", path: "C:/gallery/cat.png" }),
      }),
    ])
    useStudioStore.setState({
      activeChatThreadId: "t1",
      chatThreadView: makeChatThreadView(makeChatThread({ id: "t1" }), [
        fox,
        cat,
      ]),
    })
    render(
      <main>
        <Message view={fox} handles={pictureHandles([fox, cat])} />
        <Message view={cat} handles={pictureHandles([fox, cat])} />
        <ChatPictureViewer />
      </main>
    )
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument()

    await userEvent.click(
      screen.getAllByRole("button", { name: "Show this picture large" })[0]!
    )
    const viewer = await screen.findByRole("dialog", { name: "Image viewer" })
    expect(
      within(viewer).getByRole("img", { name: "Made in this chat" })
    ).toHaveAttribute("src", "asset://C:/gallery/g1.png")

    // The arrows step through the conversation's pictures.
    expect(
      within(viewer).queryByRole("button", { name: "Previous image" })
    ).not.toBeInTheDocument()
    await userEvent.click(
      within(viewer).getByRole("button", { name: "Next image" })
    )
    expect(
      within(viewer).getByRole("img", { name: "Made in this chat" })
    ).toHaveAttribute("src", "asset://C:/gallery/cat.png")

    await userEvent.keyboard("{Escape}")
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument()
    )
    expect(useStudioStore.getState().chatViewing).toBeNull()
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

  it("lets people select the words of both sides, but not the buttons or pictures", () => {
    const cat = makeGalleryItem({ id: "cat", path: "C:/gallery/cat.png" })
    const mine = makeChatMessageView(
      { id: "u1", role: "user", content: "write me the prompt" },
      [makeChatAsset({ role: "input", galleryItem: cat })]
    )
    const reply = makeChatMessageView({
      id: "m1",
      parentId: "u1",
      content: "Here it is, from img_1: a red fox",
    })
    renderMessage(reply, [mine, reply])

    // The whole app is select-none (globals.css); message words opt back in.
    expect(screen.getByText("write me the prompt")).toHaveClass("select-text")
    const words = screen.getByText(/Here it is/)
    expect(words).toHaveClass("select-text")
    // The thumbnail standing in for a handle is a button, so a click on it never selects.
    expect(screen.getByRole("button", { name: "Show picture 1" })).toHaveClass(
      "select-none"
    )
    // The rest stays as the app is: buttons and the pictures people sent can't be selected.
    for (const name of ["Copy", "Retry"]) {
      expect(
        screen.getByRole("button", { name }).closest(".select-text")
      ).toBeNull()
    }
    expect(
      screen.getByRole("img", { name: "Sent by you" }).closest(".select-text")
    ).toBeNull()
  })

  it("copies a handle the way the screen shows it, never the raw name", () => {
    const cat = makeGalleryItem({ id: "cat", path: "C:/gallery/cat.png" })
    const first = makeChatMessageView({ id: "m1" }, [
      makeChatAsset({ galleryItem: cat }),
    ])
    expect(
      replyCopyText(
        "  I changed img_1 and kept img_9.\n",
        pictureHandles([first])
      )
    ).toBe("I changed picture 1 and kept a picture.")
  })

  it("lets people select the line a turn that didn't finish ends with", () => {
    renderMessage(makeChatMessageView({ status: "failed" }))
    expect(screen.getByText(FAILED_FALLBACK)).toHaveClass("select-text")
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
