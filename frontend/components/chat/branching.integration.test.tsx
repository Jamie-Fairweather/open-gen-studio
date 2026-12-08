/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type {
  ChatAssetView,
  ChatMessage,
  ChatSendRequest,
  ChatThreadView,
  ChatTurnStarted,
  PromptToolsModels,
} from "@/lib/host"

/**
 * Branching against a mocked host that keeps a real message tree, the way the host's
 * tables do: Edit message, Retry and Continue from here add versions, the switcher moves
 * the head, and only a confirmed Delete removes anything. The page is the one the user
 * sees, with the real store.
 */
const { router, host, tree } = await vi.hoisted(async () => {
  const {
    makeChatAsset,
    makeChatMessage,
    makeChatThread,
    makeChatThreadView,
    makeGalleryItem,
    makePromptToolsModels,
  } = await import("@/test/fixtures")

  type Node = { message: ChatMessage; assets: ChatAssetView[] }
  const tree = {
    nodes: [] as Node[],
    head: null as string | null,
    made: 0,
    /** Every message id the host still keeps. */
    ids: () => tree.nodes.map((n) => n.message.id),
    node: (id: string) => {
      const node = tree.nodes.find((n) => n.message.id === id)
      if (!node) throw new Error("That chat message no longer exists.")
      return node
    },
    /** Write a done message, oldest first, the way the host orders versions. */
    add: (
      role: ChatMessage["role"],
      parentId: string | null,
      content: string,
      assets: ChatAssetView[] = []
    ) => {
      const id = `${role === "user" ? "u" : "m"}${++tree.made}`
      tree.nodes.push({
        message: makeChatMessage({
          id,
          parentId,
          role,
          content,
          createdAt: tree.made,
        }),
        assets,
      })
      return id
    },
    /** A reply with one picture, as a finished turn leaves it. */
    reply: (parentId: string, content: string) =>
      tree.add("assistant", parentId, content, [
        makeChatAsset({
          galleryItem: makeGalleryItem({
            id: `pic-${tree.made + 1}`,
            path: `C:/gallery/pic-${tree.made + 1}.png`,
          }),
        }),
      ]),
    view: (): ChatThreadView => {
      const branch: Node[] = []
      for (let id = tree.head; id !== null;) {
        const node = tree.node(id)
        branch.unshift(node)
        id = node.message.parentId
      }
      return makeChatThreadView(
        makeChatThread({ id: "t1", title: "Fox", headMessageId: tree.head }),
        branch.map(({ message, assets }) => {
          const siblingIds = tree.nodes
            .filter((n) => n.message.parentId === message.parentId)
            .map((n) => n.message.id)
          return {
            message,
            assets,
            siblingIds,
            siblingIndex: siblingIds.indexOf(message.id),
            siblingCount: siblingIds.length,
          }
        })
      )
    },
    /** The newest message with no reply at or below `id`. */
    newestLeaf: (id: string): string => {
      const below = (at: string): string[] => [
        at,
        ...tree.nodes
          .filter((n) => n.message.parentId === at)
          .flatMap((n) => below(n.message.id)),
      ]
      const leaves = below(id).filter(
        (at) => !tree.nodes.some((n) => n.message.parentId === at)
      )
      return leaves.sort(
        (a, b) =>
          tree.node(b).message.createdAt - tree.node(a).message.createdAt
      )[0]!
    },
    started: (userMessageId: string, messageId: string): ChatTurnStarted => {
      tree.head = messageId
      return { threadId: "t1", userMessageId, messageId }
    },
  }

  return {
    tree,
    router: { replace: vi.fn(), push: vi.fn() },
    host: {
      isTauri: vi.fn(() => true),
      listPromptToolsModels: vi.fn(async (): Promise<PromptToolsModels> =>
        makePromptToolsModels({ installed: ["qwen3.5-4b"] })
      ),
      listChatThreads: vi.fn(async () => [
        makeChatThread({ id: "t1", title: "Fox" }),
      ]),
      getChatThread: vi.fn(async (_id: string) => tree.view()),
      switchChatBranch: vi.fn(async (_threadId: string, messageId: string) => {
        tree.head = tree.newestLeaf(messageId)
        return tree.view()
      }),
      sendChatMessage: vi.fn(async (req: ChatSendRequest) => {
        const parent = req.continueFrom?.messageId ?? req.parentId ?? tree.head
        const user = tree.add("user", parent, req.text)
        return tree.started(user, tree.reply(user, `Done: ${req.text}`))
      }),
      retryChatMessage: vi.fn(async (messageId: string) => {
        const user = tree.node(messageId).message.parentId!
        return tree.started(user, tree.reply(user, "Another go."))
      }),
      editChatMessage: vi.fn(async (messageId: string, text: string) => {
        const old = tree.node(messageId)
        const user = tree.add("user", old.message.parentId, text, old.assets)
        return tree.started(user, tree.reply(user, `Done: ${text}`))
      }),
      deleteChatBranch: vi.fn(async (messageId: string) => {
        const gone = new Set<string>()
        const collect = (id: string) => {
          gone.add(id)
          tree.nodes
            .filter((n) => n.message.parentId === id)
            .forEach((n) => collect(n.message.id))
        }
        collect(messageId)
        if (tree.head !== null && gone.has(tree.head)) {
          tree.head = tree.node(messageId).message.parentId
        }
        tree.nodes = tree.nodes.filter((n) => !gone.has(n.message.id))
        return tree.view()
      }),
      getChatThinking: vi.fn(async () => true),
    },
  }
})

vi.mock("next/navigation", () => ({
  useRouter: () => router,
  useSearchParams: () => ({
    get: (k: string) => (k === "thread" ? "t1" : null),
  }),
}))

vi.mock("@/lib/chat/flag", () => ({ chatEnabled: () => true }))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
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

import { selectChatContinueFrom } from "@/components/studio/slices/chat"
import { useStudioStore } from "@/components/studio/store"
import { expectNoAxeViolations } from "@/test/axe"
import { makeBlueprint, makePromptToolsModels } from "@/test/fixtures"
import ChatPage from "@/app/(studio)/chat/page"

const initial = useStudioStore.getState()

/** The store as a fresh start of the app has it, on the Chat page. */
function freshStore() {
  useStudioStore.setState(initial, true)
  useStudioStore.setState({
    studioTab: "chat",
    promptToolsModels: makePromptToolsModels({ installed: ["qwen3.5-4b"] }),
    blueprints: [makeBlueprint({ id: "img1" })],
    blueprintsLoaded: true,
  })
}

/** Open the page on thread t1 and wait for its branch. */
async function openPage() {
  const page = render(<ChatPage />)
  await screen.findAllByRole("article")
  return page
}

const yours = () => screen.getAllByRole("article", { name: "Your message" })
const replies = () => screen.getAllByRole("article", { name: "Reply" })
/** The words of every message on screen, first first. */
const shown = () =>
  screen
    .getAllByRole("article")
    .map((a) => a.querySelector("p")?.textContent ?? "")

/** Open the ⋯ menu under the first reply's (the fox's) picture. */
async function openFoxMenu() {
  await userEvent.click(
    within(replies()[0]!).getByRole("button", { name: "More actions" })
  )
  return screen.findByRole("menu")
}

/** Pick the fox picture with Continue from here, from its ⋯ menu. */
async function continueFromFox() {
  await userEvent.click(
    within(await openFoxMenu()).getByRole("menuitemcheckbox", {
      name: "Continue from here",
    })
  )
}

/** Every message in `ids` is still kept by the host. */
function expectKept(ids: string[]) {
  expect(tree.ids()).toEqual(expect.arrayContaining(ids))
}

beforeEach(() => {
  vi.clearAllMocks()
  freshStore()
  // A fox, then a red one: u1 → m2 (picture) → u3 → m4 (picture).
  tree.nodes = []
  tree.made = 0
  const first = tree.add("user", null, "a fox")
  const fox = tree.reply(first, "Here is a fox.")
  const red = tree.add("user", fox, "make it red")
  tree.head = tree.reply(red, "Here it is in red.")
})

afterEach(() => {
  useStudioStore.setState(initial, true)
})

describe("branching", () => {
  it("edit adds a sibling, and the switcher moves between the versions", async () => {
    await openPage()
    const before = tree.ids()
    // A message with one version shows no switcher.
    expect(
      screen.queryByRole("group", { name: /^Version/ })
    ).not.toBeInTheDocument()

    await userEvent.click(
      within(yours()[0]!).getByRole("button", { name: "Edit message" })
    )
    const field = screen.getByRole("textbox", { name: "Edit your message" })
    expect(field).toHaveValue("a fox")
    expect(field).toHaveFocus()
    // The same words again send nothing.
    expect(
      within(screen.getByRole("form", { name: "Edit message" })).getByRole(
        "button",
        { name: "Send" }
      )
    ).toBeDisabled()
    await userEvent.clear(field)
    await userEvent.type(field, "a cat{Enter}")

    expect(host.editChatMessage).toHaveBeenCalledWith("u1", "a cat")
    await waitFor(() => expect(shown()).toEqual(["a cat", "Done: a cat"]))
    expect(
      within(yours()[0]!).getByRole("group", { name: "Version 2 of 2" })
    ).toHaveTextContent("2 / 2")
    expectKept(before)

    // Back to the first version: its whole branch is there, as it was.
    await userEvent.click(
      within(yours()[0]!).getByRole("button", { name: "Previous version" })
    )
    expect(host.switchChatBranch).toHaveBeenCalledWith("t1", "u1")
    await waitFor(() =>
      expect(shown()).toEqual([
        "a fox",
        "Here is a fox.",
        "make it red",
        "Here it is in red.",
      ])
    )
    const group = within(yours()[0]!).getByRole("group", {
      name: "Version 1 of 2",
    })
    expect(
      within(group).getByRole("button", { name: "Previous version" })
    ).toBeDisabled()

    // And forward again.
    await userEvent.click(
      within(group).getByRole("button", { name: "Next version" })
    )
    await waitFor(() => expect(shown()).toEqual(["a cat", "Done: a cat"]))
    expectKept(before)
  })

  it("Escape closes the edit without sending", async () => {
    await openPage()
    await userEvent.click(
      within(yours()[1]!).getByRole("button", { name: "Edit message" })
    )
    await userEvent.type(
      screen.getByRole("textbox", { name: "Edit your message" }),
      " now{Escape}"
    )
    expect(
      screen.queryByRole("form", { name: "Edit message" })
    ).not.toBeInTheDocument()
    expect(host.editChatMessage).not.toHaveBeenCalled()
  })

  it("retry adds a reply beside the old one", async () => {
    await openPage()
    const before = tree.ids()
    // Retry is on replies; Edit message is only on your own messages.
    expect(
      within(replies()[1]!).queryByRole("button", { name: "Edit message" })
    ).not.toBeInTheDocument()
    expect(
      within(yours()[1]!).queryByRole("button", { name: "Retry" })
    ).not.toBeInTheDocument()

    await userEvent.click(
      within(replies()[1]!).getByRole("button", { name: "Retry" })
    )
    expect(host.retryChatMessage).toHaveBeenCalledWith("m4")
    await waitFor(() => expect(shown().at(-1)).toBe("Another go."))
    expect(
      within(replies()[1]!).getByRole("group", { name: "Version 2 of 2" })
    ).toBeInTheDocument()
    expectKept(before)

    await userEvent.click(
      within(replies()[1]!).getByRole("button", { name: "Previous version" })
    )
    await waitFor(() => expect(shown().at(-1)).toBe("Here it is in red."))
    expectKept(before)
  })

  it("continue from here makes the next message branch from that picture", async () => {
    await openPage()
    const before = tree.ids()
    await continueFromFox()
    expect(
      within(await openFoxMenu()).getByRole("menuitemcheckbox", {
        name: "Continue from here",
      })
    ).toHaveAttribute("aria-checked", "true")
    await userEvent.keyboard("{Escape}")
    const composer = screen.getByTestId("chat-composer")
    expect(composer).toHaveTextContent(
      "Your next message continues from this picture."
    )

    await userEvent.type(
      screen.getByRole("textbox", { name: "Message" }),
      "make it blue{Enter}"
    )
    expect(host.sendChatMessage).toHaveBeenCalledWith({
      threadId: "t1",
      text: "make it blue",
      images: [],
      continueFrom: { messageId: "m2", idx: 0 },
    })
    // The new message follows the fox picture, beside "make it red".
    await waitFor(() =>
      expect(shown()).toEqual([
        "a fox",
        "Here is a fox.",
        "make it blue",
        "Done: make it blue",
      ])
    )
    const blue = tree.nodes.find((n) => n.message.content === "make it blue")!
    expect(blue.message.parentId).toBe("m2")
    expect(
      within(yours()[1]!).getByRole("group", { name: "Version 2 of 2" })
    ).toBeInTheDocument()
    // Sent once: the next message follows the new branch.
    expect(composer).not.toHaveTextContent("continues from this picture")
    expect(selectChatContinueFrom(useStudioStore.getState())).toBeNull()
    expectKept(before)
  })

  it("the Edit pill starts a message that edits that picture", async () => {
    await openPage()
    const box = screen.getByRole("textbox", { name: "Message" })
    await userEvent.click(
      within(replies()[0]!).getByRole("button", { name: "Edit" })
    )
    expect(box).toHaveValue("Edit this picture: ")
    expect(box).toHaveFocus()
    expect(screen.getByTestId("chat-composer")).toHaveTextContent(
      "Your next message continues from this picture."
    )

    await userEvent.type(box, "make it blue{Enter}")
    expect(host.sendChatMessage).toHaveBeenCalledWith({
      threadId: "t1",
      text: "Edit this picture: make it blue",
      images: [],
      continueFrom: { messageId: "m2", idx: 0 },
    })
    await waitFor(() =>
      expect(shown().at(-1)).toBe("Done: Edit this picture: make it blue")
    )

    // Words already written stay when the pill is pressed.
    await userEvent.type(box, "keep this")
    await userEvent.click(
      within(replies()[0]!).getByRole("button", { name: "Edit" })
    )
    expect(box).toHaveValue("keep this")
    expect(selectChatContinueFrom(useStudioStore.getState())).toEqual({
      messageId: "m2",
      idx: 0,
    })
  })

  it("continue from here can be taken back before sending", async () => {
    await openPage()
    await continueFromFox()
    await userEvent.click(
      screen.getByRole("button", { name: "Don't continue from this picture" })
    )
    await userEvent.type(
      screen.getByRole("textbox", { name: "Message" }),
      "bigger{Enter}"
    )
    expect(host.sendChatMessage).toHaveBeenCalledWith({
      threadId: "t1",
      text: "bigger",
      images: [],
    })
  })

  it("deletes a version only after the confirm", async () => {
    await openPage()
    await userEvent.click(
      within(replies()[1]!).getByRole("button", { name: "Retry" })
    )
    await waitFor(() => expect(shown().at(-1)).toBe("Another go."))
    const before = tree.ids()
    const retried = before.at(-1)!

    // Cancel deletes nothing.
    await userEvent.click(
      within(replies()[1]!).getByRole("button", { name: "Delete this version" })
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(dialog).toHaveTextContent("Delete this version?")
    expect(dialog).toHaveTextContent("It can't be undone.")
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" })
    )
    expect(host.deleteChatBranch).not.toHaveBeenCalled()
    expect(tree.ids()).toEqual(before)

    // Delete removes that version and nothing else.
    await userEvent.click(
      within(replies()[1]!).getByRole("button", { name: "Delete this version" })
    )
    await userEvent.click(
      within(await screen.findByRole("alertdialog")).getByRole("button", {
        name: "Delete",
      })
    )
    expect(host.deleteChatBranch).toHaveBeenCalledWith(retried)
    expect(tree.ids()).toEqual(before.filter((id) => id !== retried))
    // The screen falls back on the version before it: the old reply, now the only one.
    expect(host.switchChatBranch).toHaveBeenCalledWith("t1", "m4")
    await waitFor(() => expect(shown().at(-1)).toBe("Here it is in red."))
    expect(
      screen.queryByRole("group", { name: /^Version/ })
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Delete this version" })
    ).not.toBeInTheDocument()
  })

  it("branches survive reloading the store from the host", async () => {
    const page = await openPage()
    await userEvent.click(
      within(yours()[0]!).getByRole("button", { name: "Edit message" })
    )
    const field = screen.getByRole("textbox", { name: "Edit your message" })
    await userEvent.clear(field)
    await userEvent.type(field, "a cat{Enter}")
    await waitFor(() => expect(shown()).toEqual(["a cat", "Done: a cat"]))
    const before = tree.ids()

    // The app restarts: a fresh store reads the thread from the host again.
    page.unmount()
    freshStore()
    await openPage()
    expect(shown()).toEqual(["a cat", "Done: a cat"])
    expect(
      within(yours()[0]!).getByRole("group", { name: "Version 2 of 2" })
    ).toBeInTheDocument()
    await userEvent.click(
      within(yours()[0]!).getByRole("button", { name: "Previous version" })
    )
    await waitFor(() =>
      expect(shown()).toEqual([
        "a fox",
        "Here is a fox.",
        "make it red",
        "Here it is in red.",
      ])
    )
    expect(tree.ids()).toEqual(before)
    await expectNoAxeViolations()
  })
})
