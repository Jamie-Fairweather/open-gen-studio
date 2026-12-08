/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { act, fireEvent, render, screen } from "@testing-library/react"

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
import { Conversation } from "./conversation"

const initial = useStudioStore.getState()

/** jsdom lays nothing out: a scroll box with this much content, and room for 300 px. */
const box = { scrollHeight: 1000, clientHeight: 300 }
const scrollTops = new WeakMap<Element, number>()
const scrollTopWas = Object.getOwnPropertyDescriptor(
  Element.prototype,
  "scrollTop"
)

beforeEach(() => {
  box.scrollHeight = 1000
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(
    () => box.scrollHeight
  )
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(
    () => box.clientHeight
  )
  Object.defineProperty(Element.prototype, "scrollTop", {
    configurable: true,
    get(this: Element) {
      return scrollTops.get(this) ?? 0
    },
    set(this: Element, value: number) {
      scrollTops.set(this, value)
    },
  })
})

afterEach(() => {
  useStudioStore.setState(initial, true)
  vi.restoreAllMocks()
  if (scrollTopWas) {
    Object.defineProperty(Element.prototype, "scrollTop", scrollTopWas)
  }
})

/** Show `messages` as the open thread t1. */
function show(messages: ChatMessageView[]) {
  act(() =>
    useStudioStore.setState({
      activeChatThreadId: "t1",
      chatThinking: true,
      chatThreadView: makeChatThreadView(
        makeChatThread({ id: "t1" }),
        messages
      ),
    })
  )
}

const mine = makeChatMessageView({ id: "u1", role: "user", content: "a fox" })
const reply = (content: string) =>
  makeChatMessageView({ id: "m1", parentId: "u1", status: "running", content })

describe("conversation scrolling", () => {
  it("goes to the bottom for a new message, and keeps the newest in view", () => {
    show([mine, reply("")])
    render(<Conversation hasThread />)
    const scroller = screen.getByRole("region", { name: "Conversation" })
    // The app's themed ScrollArea scrolls it, not the browser's own scrollbar.
    expect(scroller).toHaveAttribute("data-slot", "scroll-area-viewport")
    expect(scroller.scrollTop).toBe(1000)

    // The reply grows and its picture loads: still at the bottom.
    box.scrollHeight = 1400
    show([
      mine,
      makeChatMessageView(
        { id: "m1", parentId: "u1", status: "done", content: "Here it is." },
        [makeChatAsset()]
      ),
    ])
    expect(scroller.scrollTop).toBe(1400)
    box.scrollHeight = 1900
    fireEvent.load(screen.getByRole("img", { name: "Made in this chat" }))
    expect(scroller.scrollTop).toBe(1900)
  })

  it("opens a thread a restart reopens at the bottom", () => {
    // Startup opens the thread before its messages are read.
    act(() =>
      useStudioStore.setState({
        activeChatThreadId: "t1",
        chatThinking: true,
        chatThreadView: null,
      })
    )
    render(<Conversation hasThread />)
    const scroller = screen.getByRole("region", { name: "Conversation" })
    expect(screen.getByText("Opening the chat…")).toBeInTheDocument()
    box.scrollHeight = 2400
    show([mine, reply("Here it is.")])
    expect(scroller.scrollTop).toBe(2400)
  })

  it("leaves the user where they scrolled to read, until they send again", () => {
    show([mine, reply("")])
    render(<Conversation hasThread />)
    const scroller = screen.getByRole("region", { name: "Conversation" })

    // The user scrolls up to read.
    scroller.scrollTop = 100
    fireEvent.scroll(scroller)
    box.scrollHeight = 1400
    show([mine, reply("Making a fox in the snow.")])
    expect(scroller.scrollTop).toBe(100)

    // A new message (the user sent again): back to the bottom.
    show([
      mine,
      reply("Making a fox in the snow."),
      makeChatMessageView({
        id: "u2",
        parentId: "m1",
        role: "user",
        content: "bigger",
      }),
    ])
    expect(scroller.scrollTop).toBe(1400)
  })
})
