/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const host = vi.hoisted(() => {
  let thinking = true
  return {
    saveTempToolImage: vi.fn(async (_bytes: Uint8Array) => "C:/up/drop.png"),
    pasteToolImage: vi.fn(
      async (): Promise<string | null> => "C:/up/paste.png"
    ),
    // The host keeps the switch, so a fresh read sees the last write.
    getChatThinking: vi.fn(async () => thinking),
    setChatThinking: vi.fn(async (on: boolean) => {
      thinking = on
    }),
    reset: () => {
      thinking = true
    },
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    isTauri: () => true,
    saveTempToolImage: host.saveTempToolImage,
    pasteToolImage: host.pasteToolImage,
    getChatThinking: host.getChatThinking,
    setChatThinking: host.setChatThinking,
  })
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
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

import type { ChatDraft } from "@/components/studio/slices/chat"
import { useStudioStore } from "@/components/studio/store"
import { notifyError } from "@/lib/notify"
import { expectNoAxeViolations } from "@/test/axe"
import { makeGalleryItem } from "@/test/fixtures"
import { Composer } from "./composer"

const initial = useStudioStore.getState()
const onSend = vi.fn(async (_draft: ChatDraft) => true)
const onStop = vi.fn()

function renderComposer(running = false) {
  return render(
    <main>
      <Composer running={running} onSend={onSend} onStop={onStop} />
    </main>
  )
}

const message = () => screen.getByRole("textbox", { name: "Message" })
const send = () => screen.getByRole("button", { name: "Send" })

beforeEach(() => {
  vi.clearAllMocks()
  host.reset()
  useStudioStore.setState(initial, true)
  useStudioStore.setState({ chatThinking: true })
})

afterEach(() => {
  useStudioStore.setState(initial, true)
})

describe("chat composer", () => {
  it("sends the message with the button, then clears it", async () => {
    renderComposer()
    expect(send()).toBeDisabled()
    await userEvent.type(message(), "  a fox in the snow ")
    await userEvent.click(send())
    expect(onSend).toHaveBeenCalledWith({
      text: "a fox in the snow",
      images: [],
    })
    expect(message()).toHaveValue("")
    await expectNoAxeViolations()
  })

  it("sends with Enter, and Shift+Enter starts a new line", async () => {
    renderComposer()
    await userEvent.type(message(), "a fox{Shift>}{Enter}{/Shift}in snow")
    expect(onSend).not.toHaveBeenCalled()
    expect(message()).toHaveValue("a fox\nin snow")
    await userEvent.type(message(), "{Enter}")
    expect(onSend).toHaveBeenCalledWith({
      text: "a fox\nin snow",
      images: [],
    })
  })

  it("keeps the draft when the message wasn't sent", async () => {
    onSend.mockResolvedValueOnce(false)
    renderComposer()
    await userEvent.type(message(), "a fox{Enter}")
    expect(onSend).toHaveBeenCalledOnce()
    expect(message()).toHaveValue("a fox")
  })

  it("adds a dropped picture and sends it", async () => {
    renderComposer()
    fireEvent.drop(screen.getByTestId("chat-composer"), {
      dataTransfer: {
        types: ["Files"],
        files: [new File(["x"], "fox.png", { type: "image/png" })],
      },
    })
    expect(
      await screen.findByRole("img", { name: "Attachment 1" })
    ).toHaveAttribute("src", "asset://C:/up/drop.png")
    expect(host.saveTempToolImage).toHaveBeenCalledOnce()
    // A picture alone is enough to send.
    await userEvent.click(send())
    expect(onSend).toHaveBeenCalledWith({
      text: "",
      images: [{ kind: "file", path: "C:/up/drop.png" }],
    })
    expect(
      screen.queryByRole("img", { name: "Attachment 1" })
    ).not.toBeInTheDocument()
  })

  it("refuses a dropped file it can't use, before saving it", async () => {
    renderComposer()
    fireEvent.drop(screen.getByTestId("chat-composer"), {
      dataTransfer: {
        types: ["Files"],
        files: [new File(["x"], "a.gif", { type: "image/gif" })],
      },
    })
    await waitFor(() =>
      expect(notifyError).toHaveBeenCalledWith(
        expect.stringMatching(/PNG, JPEG or WebP/),
        "Can't use that picture",
        "chat-picture"
      )
    )
    expect(host.saveTempToolImage).not.toHaveBeenCalled()
  })

  it("adds a pasted picture from Ctrl+V and from Paste", async () => {
    renderComposer()
    // Pasted text types as usual.
    fireEvent.paste(message(), {
      clipboardData: { getData: () => "words", types: ["text/plain"] },
    })
    expect(host.pasteToolImage).not.toHaveBeenCalled()

    fireEvent.paste(message(), {
      clipboardData: { getData: () => "", types: ["Files"] },
    })
    expect(
      await screen.findByRole("img", { name: "Attachment 1" })
    ).toHaveAttribute("src", "asset://C:/up/paste.png")

    host.pasteToolImage.mockResolvedValueOnce("C:/up/paste2.png")
    await userEvent.click(
      screen.getByRole("button", { name: "Paste a picture" })
    )
    await screen.findByRole("img", { name: "Attachment 2" })
    await userEvent.click(send())
    expect(onSend).toHaveBeenCalledWith({
      text: "",
      images: [
        { kind: "file", path: "C:/up/paste.png" },
        { kind: "file", path: "C:/up/paste2.png" },
      ],
    })
  })

  it("picks pictures from the Gallery, and removes one again", async () => {
    useStudioStore.setState({
      gallery: [
        makeGalleryItem({ id: "g1" }),
        makeGalleryItem({ id: "v1", category: "video" }),
        makeGalleryItem({ id: "g2", path: "C:/gallery/g2.png" }),
      ],
    })
    renderComposer()
    await userEvent.click(
      screen.getByRole("button", { name: "Pick from the Gallery" })
    )
    // Only pictures can be sent.
    expect(
      screen.getAllByRole("button", { name: /^Gallery picture/ })
    ).toHaveLength(2)
    await userEvent.click(
      screen.getByRole("button", { name: "Gallery picture 1" })
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Gallery picture 2" })
    )
    expect(
      screen.getByRole("button", { name: "Gallery picture 1" })
    ).toHaveAttribute("aria-pressed", "true")
    await userEvent.click(
      screen.getByRole("button", { name: "Remove picture 1" })
    )
    await userEvent.type(message(), "make it red{Enter}")
    expect(onSend).toHaveBeenCalledWith({
      text: "make it red",
      images: [{ kind: "gallery", id: "g2" }],
    })
  })

  it("offers Stop instead of Send while a turn runs", async () => {
    renderComposer(true)
    expect(
      screen.queryByRole("button", { name: "Send" })
    ).not.toBeInTheDocument()
    await userEvent.type(message(), "next{Enter}")
    expect(onSend).not.toHaveBeenCalled()
    await userEvent.click(screen.getByRole("button", { name: "Stop" }))
    expect(onStop).toHaveBeenCalledOnce()
  })

  it("keeps the thinking switch across a reload", async () => {
    useStudioStore.setState({ chatThinking: null })
    const { unmount } = renderComposer()
    const toggle = () => screen.getByRole("switch", { name: "Thinking" })
    // Unread yet: shown on (the default) but can't be changed.
    expect(toggle()).toHaveAttribute("aria-disabled", "true")
    await useStudioStore.getState().loadChatThinking()
    await waitFor(() => expect(toggle()).toBeChecked())
    await userEvent.click(toggle())
    expect(host.setChatThinking).toHaveBeenCalledWith(false)
    expect(toggle()).not.toBeChecked()
    unmount()

    // A fresh store reads the switch back from the host.
    useStudioStore.setState(initial, true)
    renderComposer()
    await useStudioStore.getState().loadChatThinking()
    await waitFor(() => expect(toggle()).not.toBeChecked())
  })
})
