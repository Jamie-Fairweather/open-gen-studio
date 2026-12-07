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
import { pictureHandles } from "@/lib/chat/picture-handles"
import type {
  ChatMessage,
  ChatMessageView,
  ChatPart,
  ModelLicense,
} from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import {
  makeBlueprint,
  makeChatMessageView,
  makeChatThread,
  makeChatThreadView,
} from "@/test/fixtures"
import { Message } from "./message"
import { approvalText, termsWords } from "./license-question"

const initial = useStudioStore.getState()

afterEach(() => {
  useStudioStore.setState(initial, true)
})

const nonCommercial: ModelLicense = {
  name: "FLUX.2 Non-Commercial",
  url: "https://example.com/license",
  commercialUse: "no",
  terms: "Non-commercial use only.",
}

/** The Blueprints the store lists: the thread's (open terms) and a stricter one. */
const blueprints = [
  makeBlueprint({
    id: "zimg",
    name: "Z-Image Turbo",
    license: {
      name: "Apache-2.0",
      url: "https://example.com/apache",
      commercialUse: "yes",
      terms: "Free for any use.",
    },
  }),
  makeBlueprint({
    id: "klein",
    name: "Flux.2 Klein",
    arch: "flux2",
    license: nonCommercial,
  }),
]

/** A reply whose parts are `parts`. */
function reply(parts: ChatPart[], partial: Partial<ChatMessage> = {}) {
  return makeChatMessageView({
    id: "r1",
    content: "Done.",
    partsJson: JSON.stringify(parts),
    ...partial,
  })
}

/** Open thread `t1` (made with z-image) showing `messages`, with `extra` store state. */
function renderThread(
  messages: ChatMessageView[],
  extra: Partial<ReturnType<typeof useStudioStore.getState>> = {}
) {
  const view = {
    ...makeChatThreadView(makeChatThread({ id: "t1" }), messages),
    settings: { blueprintId: "zimg", keepUntouched: true },
  }
  useStudioStore.setState({
    blueprints,
    activeChatThreadId: "t1",
    chatThreadView: view,
    ...extra,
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

const edit: ChatPart[] = [
  {
    type: "reply",
    text: "Making it red.",
    reasoning: "They want the raincoat red.",
    call: {
      name: "edit_image",
      arguments: [
        ["image", "img_1"],
        ["instruction", "make the raincoat red leather"],
      ],
    },
    echo: "",
  },
  {
    type: "toolResult",
    tool: "edit_image",
    blueprintId: "klein",
    ok: true,
    images: ["img_2"],
    response:
      '{"ok":true,"new_images":["img_2"],"kept_untouched":"14% of the picture changed"}',
  },
]

describe("license question", () => {
  const confirm: ChatPart[] = [
    edit[0],
    {
      type: "toolResult",
      tool: "edit_image",
      blueprintId: null,
      ok: false,
      images: [],
      response:
        '{"ok":false,"needs_confirmation":"Editing needs klein. The user was asked to approve it."}',
    },
    {
      type: "confirm",
      from: "zimg",
      to: "klein",
      fromTerms: "yes",
      toTerms: "no",
    },
  ]

  it("asks before a stricter license, and the yes approves that Blueprint", async () => {
    const submitChatMessage = vi.fn(async () => true)
    renderThread([reply(confirm, { content: "" })], { submitChatMessage })
    const question = screen.getByRole("group", { name: "License question" })
    expect(question).toHaveTextContent(
      "This edit needs Flux.2 Klein, whose license is stricter (non-commercial only) than Z-Image Turbo's (commercial use allowed)."
    )
    await expectNoAxeViolations()

    const yes = within(question).getByRole("button", {
      name: "Use Flux.2 Klein",
    })
    await userEvent.click(yes)
    expect(submitChatMessage).toHaveBeenCalledWith({
      text: approvalText("Flux.2 Klein"),
      images: [],
      approvedBlueprintId: "klein",
    })
    // Sent once: the button waits for the turn.
    expect(yes).toBeDisabled()
  })

  it("lets the yes be sent again when the host refused it", async () => {
    const submitChatMessage = vi.fn(async () => false)
    renderThread([reply(confirm)], { submitChatMessage })
    const yes = screen.getByRole("button", { name: "Use Flux.2 Klein" })
    await userEvent.click(yes)
    expect(yes).toBeEnabled()
  })

  it("offers no button once the question was answered", () => {
    const answer = makeChatMessageView({
      id: "u2",
      role: "user",
      content: approvalText("Flux.2 Klein"),
    })
    renderThread([reply(confirm), answer])
    expect(
      screen.getByRole("group", { name: "License question" })
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Use Flux.2 Klein" })
    ).not.toBeInTheDocument()
  })

  it("shows nothing about how the reply was made", () => {
    renderThread([reply(confirm)])
    for (const text of ["What I did", "Show reasoning", "Prompt sent"]) {
      expect(screen.queryByText(text)).not.toBeInTheDocument()
    }
    expect(
      screen.queryByText("make the raincoat red leather")
    ).not.toBeInTheDocument()
    expect(
      screen.queryByText("They want the raincoat red.")
    ).not.toBeInTheDocument()
  })

  it("says each license's terms in a few words", () => {
    expect(termsWords("revenueCap")).toBe("free under a revenue cap")
    expect(termsWords(null)).toBe("your own model")
  })
})
