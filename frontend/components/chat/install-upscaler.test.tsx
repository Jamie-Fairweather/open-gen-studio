/** @vitest-environment jsdom */
import { act } from "react"
import { afterEach, describe, expect, it, vi } from "vitest"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { HostFns } from "@/test/mocks/host"

const host = vi.hoisted(() => ({
  ensureDownload: vi.fn<HostFns["ensureDownload"]>(async () => ({
    status: "queued",
    jobId: "d1",
    message: null,
  })),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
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
import type { ChatMessageView, ChatPart } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import {
  makeChatMessageView,
  makeChatThread,
  makeChatThreadView,
  makeUpscaler,
} from "@/test/fixtures"
import { Message } from "./message"

const initial = useStudioStore.getState()

afterEach(() => {
  useStudioStore.setState(initial, true)
  host.ensureDownload.mockClear()
})

/** The parts of a reply whose upscale found no upscaler installed. */
const needsUpscaler: ChatPart[] = [
  {
    type: "reply",
    text: "Upscaling it.",
    reasoning: null,
    call: { name: "upscale", arguments: [["image", "img_1"]] },
    echo: "",
  },
  {
    type: "toolResult",
    tool: "upscale",
    blueprintId: null,
    ok: false,
    images: [],
    response:
      '{"ok":false,"error":"No upscaler is installed.","needs_upscaler":"Nomos2"}',
  },
  {
    type: "installUpscaler",
    modelId: "4x-nomos2-hq-dat2",
    name: "4x Nomos2 HQ DAT2",
  },
  {
    type: "reply",
    text: "Install it below and ask again, or I can make a larger new picture.",
    reasoning: null,
    call: null,
    echo: "",
  },
]

/** Show thread `t1` with `messages`, the upscale catalog listing Nomos2 as `ready`. */
function renderThread(messages: ChatMessageView[], ready = false) {
  useStudioStore.setState({
    upscaleModels: [makeUpscaler({ ready })],
    activeChatThreadId: "t1",
    chatThreadView: makeChatThreadView(makeChatThread({ id: "t1" }), messages),
  })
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

const reply = makeChatMessageView({
  id: "r1",
  content:
    "Install it below and ask again, or I can make a larger new picture.",
  partsJson: JSON.stringify(needsUpscaler),
})

describe("install upscaler card", () => {
  it("offers the upscaler and starts the Catalog install", async () => {
    renderThread([reply])
    const card = screen.getByRole("group", { name: "Install an upscaler" })
    expect(card).toHaveTextContent(
      "Making a picture bigger needs an upscaler. Install Nomos2, then ask again."
    )
    await expectNoAxeViolations()

    await userEvent.click(
      within(card).getByRole("button", { name: "Install Nomos2" })
    )
    expect(host.ensureDownload).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "upscale", id: "4x-nomos2-hq-dat2" })
    )
    // While it downloads, the button waits.
    await waitFor(() =>
      expect(
        within(card).getByRole("button", { name: "Installing…" })
      ).toBeDisabled()
    )

    // Once installed, the user asks again.
    act(() => {
      useStudioStore.setState({
        upscaleModels: [makeUpscaler({ ready: true })],
      })
    })
    expect(card).toHaveTextContent(
      "Nomos2 is installed. Ask again to make the picture bigger."
    )
    expect(within(card).queryByRole("button")).not.toBeInTheDocument()
  })

  it("uses the name the turn saved when the catalog doesn't list the upscaler", () => {
    useStudioStore.setState({ upscaleModels: [] })
    render(<Message view={reply} handles={pictureHandles([reply])} />)
    expect(
      screen.getByRole("button", { name: "Install 4x Nomos2 HQ DAT2" })
    ).toBeInTheDocument()
  })

  it("shows nothing for a reply that names no upscaler", () => {
    renderThread([makeChatMessageView({ id: "r2", content: "Here it is." })])
    expect(
      screen.queryByRole("group", { name: "Install an upscaler" })
    ).not.toBeInTheDocument()
  })

  it("keeps the agent's offer of a larger new picture as the reply", () => {
    renderThread([reply])
    expect(
      screen.getByText(
        "Install it below and ask again, or I can make a larger new picture."
      )
    ).toBeInTheDocument()
  })
})
