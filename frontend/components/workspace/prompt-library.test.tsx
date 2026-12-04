/** @vitest-environment jsdom */
import { beforeEach, describe, expect, it, vi } from "vitest"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { PromptEntry, PromptList } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"

function entry(partial: Partial<PromptEntry> & { id: string }): PromptEntry {
  return {
    prompt: `prompt ${partial.id}`,
    negative: "",
    usedAt: 1,
    savedAt: null,
    ...partial,
  }
}

const library = vi.hoisted(() => ({
  recent: [] as PromptEntry[],
  saved: [] as PromptEntry[],
}))

const host = vi.hoisted(() => ({
  listPrompts: vi.fn(
    async (list: PromptList, query: string = ""): Promise<PromptEntry[]> =>
      library[list].filter((e: PromptEntry) =>
        query
          .toLowerCase()
          .split(/\s+/)
          .every((w: string) => e.prompt.toLowerCase().includes(w))
      )
  ),
  savePrompt: vi.fn(async (prompt: string, negative = "") => ({
    id: "new",
    prompt,
    negative,
    usedAt: null,
    savedAt: 5,
  })),
  unsavePrompt: vi.fn(async () => {}),
  forgetPrompt: vi.fn(async () => {}),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

import { notifyHostError } from "@/lib/host-error"
import { PromptLibrary } from "./prompt-library"

describe("PromptLibrary", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    library.recent = [
      entry({ id: "r1", prompt: "a red fox", negative: "blurry" }),
      entry({ id: "r2", prompt: "a {red|blue} car", savedAt: 3 }),
    ]
    library.saved = [
      entry({ id: "r2", prompt: "a {red|blue} car", savedAt: 3 }),
    ]
  })

  it("lists recent prompts and puts one in the bar", async () => {
    const onUse = vi.fn()
    const { container } = render(
      <PromptLibrary prompt="" negativePrompt="" onUse={onUse} />
    )
    const list = await screen.findByRole("list", { name: "Recent prompts" })
    expect(within(list).getAllByRole("listitem")).toHaveLength(2)
    expect(within(list).getByText("Avoid: blurry")).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: /a red fox/ }))
    expect(onUse).toHaveBeenCalledWith(library.recent[0])
    // Nothing typed: nothing to save.
    expect(screen.getByRole("button", { name: "Save prompt" })).toBeDisabled()
    await expectNoAxeViolations(container)
  })

  it("searches, and says when nothing matches", async () => {
    render(<PromptLibrary prompt="" negativePrompt="" onUse={vi.fn()} />)
    await screen.findByText("a red fox")
    await userEvent.type(screen.getByLabelText("Search prompts"), "car")
    await waitFor(() =>
      expect(host.listPrompts).toHaveBeenLastCalledWith("recent", "car")
    )
    await waitFor(() => expect(screen.queryByText("a red fox")).toBeNull())
    expect(screen.getByText("a {red|blue} car")).toBeInTheDocument()

    await userEvent.type(screen.getByLabelText("Search prompts"), " boat")
    expect(
      await screen.findByText("No prompts match your search.")
    ).toBeInTheDocument()
  })

  it("shows saved prompts on their own tab, and empty lists explain themselves", async () => {
    render(<PromptLibrary prompt="" negativePrompt="" onUse={vi.fn()} />)
    await screen.findByText("a red fox")
    await userEvent.click(screen.getByRole("tab", { name: "Saved" }))
    const list = await screen.findByRole("list", { name: "Saved prompts" })
    expect(within(list).getAllByRole("listitem")).toHaveLength(1)
    // Saved prompts are taken off with the star, not removed from recent.
    expect(
      screen.queryByRole("button", { name: "Remove from recent" })
    ).toBeNull()

    library.saved = []
    await userEvent.click(
      within(list).getByRole("button", { name: "Star prompt" })
    )
    expect(host.unsavePrompt).toHaveBeenCalledWith("r2")
    expect(
      await screen.findByText(
        "Nothing saved yet. Star a prompt to keep it here."
      )
    ).toBeInTheDocument()

    library.recent = []
    await userEvent.click(screen.getByRole("tab", { name: "Recent" }))
    expect(
      await screen.findByText("Prompts you generate with show up here.")
    ).toBeInTheDocument()
  })

  it("stars, unstars and forgets recent prompts", async () => {
    render(<PromptLibrary prompt="" negativePrompt="" onUse={vi.fn()} />)
    const list = await screen.findByRole("list", { name: "Recent prompts" })
    const [fox, car] = within(list).getAllByRole("listitem")
    const foxStar = within(fox).getByRole("button", { name: "Star prompt" })
    expect(foxStar).toHaveAttribute("aria-pressed", "false")
    expect(
      within(car).getByRole("button", { name: "Star prompt" })
    ).toHaveAttribute("aria-pressed", "true")

    await userEvent.click(foxStar)
    expect(host.savePrompt).toHaveBeenCalledWith("a red fox", "blurry")
    await userEvent.click(
      within(car).getByRole("button", { name: "Star prompt" })
    )
    expect(host.unsavePrompt).toHaveBeenCalledWith("r2")

    // Each change reads the list again.
    await waitFor(() => expect(host.listPrompts).toHaveBeenCalledTimes(3))

    library.recent = [library.recent[1]]
    await userEvent.click(
      within(
        screen.getByText("a red fox").closest("li") as HTMLElement
      ).getByRole("button", { name: "Remove from recent" })
    )
    expect(host.forgetPrompt).toHaveBeenCalledWith("r1")
    await waitFor(() => expect(screen.queryByText("a red fox")).toBeNull())
  })

  it("saves the prompt in the bar with its negative", async () => {
    render(
      <PromptLibrary
        prompt="  a misty forest "
        negativePrompt=" people "
        onUse={vi.fn()}
      />
    )
    await screen.findByText("a red fox")
    await userEvent.click(screen.getByRole("button", { name: "Save prompt" }))
    expect(host.savePrompt).toHaveBeenCalledWith("a misty forest", "people")
    expect(await screen.findByRole("button", { name: "Saved" })).toBeDisabled()
  })

  it("shows the bar's prompt as saved when the library already holds it", async () => {
    render(
      <PromptLibrary
        prompt="a {red|blue} car"
        negativePrompt=""
        onUse={vi.fn()}
      />
    )
    expect(await screen.findByRole("button", { name: "Saved" })).toBeDisabled()
  })

  it("says so when the library can't be read or changed", async () => {
    host.listPrompts.mockRejectedValueOnce(new Error("db locked"))
    render(<PromptLibrary prompt="x" negativePrompt="" onUse={vi.fn()} />)
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        expect.any(Error),
        "Couldn't load your prompts"
      )
    )
    host.savePrompt.mockRejectedValueOnce(new Error("nope"))
    await userEvent.click(screen.getByRole("button", { name: "Save prompt" }))
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't save the prompt"
    )
  })
})
