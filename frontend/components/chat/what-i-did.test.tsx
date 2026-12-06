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
import { approvalText } from "./what-i-did"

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

const generate: ChatPart[] = [
  {
    type: "reply",
    text: "Making a fox.",
    reasoning: "They want one picture.",
    call: {
      name: "generate_image",
      arguments: [
        ["prompt", "a fox in a yellow raincoat, watercolour"],
        ["count", "1"],
      ],
    },
    echo: "",
  },
  {
    type: "toolResult",
    tool: "generate_image",
    blueprintId: "zimg",
    ok: true,
    images: ["img_1"],
    response: '{"ok":true,"new_images":["img_1"]}',
  },
]

const edit: ChatPart[] = [
  {
    type: "reply",
    text: "Making it red.",
    reasoning: null,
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

describe("What I did", () => {
  it("lists each tool call with its Blueprint, the prompt sent and the result", async () => {
    renderThread([reply([...generate, ...edit])])
    await userEvent.click(screen.getByText("What I did"))
    const steps = screen.getAllByRole("listitem")
    expect(steps).toHaveLength(2)

    await userEvent.click(steps[0].querySelector("summary")!)
    expect(within(steps[0]).getByText("Z-Image Turbo")).toBeInTheDocument()
    expect(
      within(steps[0]).getByText("a fox in a yellow raincoat, watercolour")
    ).toBeInTheDocument()
    expect(within(steps[0]).getAllByText("Made 1 picture.")).not.toHaveLength(0)
    // The thread's own Blueprint: no license badge.
    expect(
      within(steps[0]).queryByText("Non-commercial")
    ).not.toBeInTheDocument()

    await userEvent.click(steps[1].querySelector("summary")!)
    expect(within(steps[1]).getByText("Flux.2 Klein")).toBeInTheDocument()
    expect(
      within(steps[1]).getByText("make the raincoat red leather")
    ).toBeInTheDocument()
    expect(
      within(steps[1]).getByText(
        "Keep untouched areas: 14% of the picture changed"
      )
    ).toBeInTheDocument()
    await expectNoAxeViolations()
  })

  it("shows the license badge when the host switched Blueprint", () => {
    renderThread([reply(edit)])
    const step = screen.getByRole("listitem")
    // On the fold's own line, so it shows without opening the step.
    expect(
      within(step.querySelector("summary")!).getByText("Non-commercial")
    ).toBeInTheDocument()
    expect(
      within(step).getByText("(switched for this step)")
    ).toBeInTheDocument()
    expect(
      within(step).getByRole("button", {
        name: "Open the FLUX.2 Non-Commercial license",
      })
    ).toBeInTheDocument()
  })

  it("shows no switch when the thread has no Blueprint of its own", () => {
    const messages = [reply(edit)]
    renderThread(messages, {
      chatThreadView: {
        ...makeChatThreadView(makeChatThread({ id: "t1" }), messages),
        settings: { blueprintId: null, keepUntouched: true },
      },
    })
    const step = screen.getByRole("listitem")
    expect(within(step).getByText("Flux.2 Klein")).toBeInTheDocument()
    expect(
      within(step).queryByText("(switched for this step)")
    ).not.toBeInTheDocument()
    expect(within(step).queryByText("Non-commercial")).not.toBeInTheDocument()
  })

  it("shows the reasoning fold when the model thought first", async () => {
    renderThread([reply(generate)])
    await userEvent.click(screen.getByText("Show reasoning"))
    expect(screen.getByText("They want one picture.")).toBeInTheDocument()
  })

  it("adds nothing to a reply that called no tool, nor to the user's message", () => {
    renderThread([
      makeChatMessageView({ id: "u1", role: "user", content: "Hi" }),
      reply([
        { type: "reply", text: "Hi!", reasoning: null, call: null, echo: "" },
      ]),
    ])
    expect(screen.queryByText("What I did")).not.toBeInTheDocument()
    expect(screen.queryByText("Show reasoning")).not.toBeInTheDocument()
  })
})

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
})
