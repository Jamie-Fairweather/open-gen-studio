/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { expectNoAxeViolations } from "@/test/axe"

const { host, notify, store } = vi.hoisted(() => {
  const host = {
    listBlueprints: vi.fn(),
    listLoras: vi.fn(),
    packThumbnailSrc: vi.fn((p: string) => `asset://${p}?v=1`),
    openUserBlueprintsDir: vi.fn(async () => "/bp"),
    openUserLorasDir: vi.fn(async () => "/lora"),
    deleteUserBlueprint: vi.fn(async () => ({
      removed: 1,
      kept: 0,
      skipped: 0,
      failed: [] as string[],
    })),
    deleteUserLora: vi.fn(async () => ({
      removed: 0,
      kept: 1,
      skipped: 0,
      failed: [] as string[],
    })),
  }
  const notify = {
    notifyError: vi.fn(),
    notifySuccess: vi.fn(),
    notifyWarning: vi.fn(),
  }
  const store = { setUnsavedEdits: vi.fn() }
  return { host, notify, store }
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/components/ui/tabs", async () => {
  const React = await import("react")
  const TabsCtx = React.createContext<{
    onValueChange?: (v: string | number | null) => void
  }>({})
  return {
    Tabs: ({
      value,
      onValueChange,
      children,
    }: {
      value?: string
      onValueChange?: (v: string | number | null) => void
      children: React.ReactNode
    }) => (
      <TabsCtx.Provider value={{ onValueChange }}>
        <button
          type="button"
          aria-label="invalid-mode"
          className="sr-only"
          onClick={() => onValueChange?.(null)}
        />
        <div data-testid="tabs" data-value={value}>
          {children}
        </div>
      </TabsCtx.Provider>
    ),
    TabsList: ({ children }: { children: React.ReactNode }) => (
      <div role="tablist">{children}</div>
    ),
    TabsTab: ({
      value,
      children,
    }: {
      value: string
      children: React.ReactNode
    }) => {
      const ctx = React.useContext(TabsCtx)
      return (
        <button
          type="button"
          role="tab"
          onClick={() => ctx.onValueChange?.(value)}
        >
          {children}
        </button>
      )
    },
  }
})
vi.mock("@/lib/host", () => host)
vi.mock("@/lib/notify", () => notify)
vi.mock("@/components/studio/store", () => ({
  useStudioStore: Object.assign(
    (sel: (s: typeof store) => unknown) => sel(store),
    {
      getState: () => ({
        setLoraStack: (fn: (p: { id: string }[]) => { id: string }[]) =>
          fn([{ id: "lora1" }, { id: "other" }]),
      }),
    }
  ),
}))
vi.mock("./recipe-blueprint-form", () => ({
  RecipeBlueprintForm: ({
    editBlueprintId,
    onSaved,
    onDelete,
    onEditCleared,
    onDirtyChange,
  }: {
    editBlueprintId?: string | null
    onSaved: (id: string) => void
    onDelete?: () => void
    onEditCleared?: () => void
    onDirtyChange?: (dirty: boolean) => void
  }) => (
    <div>
      <span>editing-{editBlueprintId ?? "new"}</span>
      <button type="button" onClick={() => onDirtyChange?.(true)}>
        dirty-bp
      </button>
      <button type="button" onClick={() => onSaved("bp1")}>
        save-bp
      </button>
      <button type="button" onClick={() => onDelete?.()}>
        del-bp
      </button>
      <button type="button" onClick={() => onEditCleared?.()}>
        clear-bp
      </button>
    </div>
  ),
}))
vi.mock("./creator-lora-form", () => ({
  CreatorLoraForm: ({
    onSaved,
    onDelete,
    onDirtyChange,
  }: {
    onSaved: (p: { id: string }) => void
    onDelete?: () => void
    onDirtyChange?: (dirty: boolean) => void
  }) => (
    <div>
      <button type="button" onClick={() => onDirtyChange?.(true)}>
        dirty-lora
      </button>
      <button type="button" onClick={() => onSaved({ id: "lora1" })}>
        save-lora
      </button>
      <button type="button" onClick={() => onDelete?.()}>
        del-lora
      </button>
    </div>
  ),
}))

import { CreatorPanel } from "./creator-panel"

describe("CreatorPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    host.listBlueprints.mockResolvedValue([
      {
        id: "bp1",
        name: "Alpha",
        source: "mine",
        description: "desc",
        arch: "z-image",
        thumbnailPath: "/t.png",
      },
      {
        id: "bp2",
        name: "Beta",
        source: "mine",
        description: "",
        arch: "",
        thumbnailPath: null,
      },
    ])
    host.listLoras.mockResolvedValue([
      {
        id: "lora1",
        name: "L1",
        source: "mine",
        arches: ["a", "b", "c", "d"],
        variantCount: 4,
        variantsReady: 2,
        thumbnailPath: "/lt.png",
      },
      {
        id: "lora2",
        name: "L2",
        source: "mine",
        arches: ["z-image"],
        variantCount: 1,
        variantsReady: 1,
        thumbnailPath: null,
      },
    ])
  })

  it("opens on the LoRA list when asked (the LoRA picker's Add a LoRA)", async () => {
    render(<CreatorPanel onBlueprintsChanged={vi.fn()} initialMode="lora" />)
    await waitFor(() => expect(screen.getByText("L1")).toBeInTheDocument())
    expect(screen.queryByText("Alpha")).toBeNull()
  })

  it("lists, creates, edits, deletes, reveals, modes", async () => {
    const onBlueprintsChanged = vi.fn()
    const onEditCleared = vi.fn()
    const { rerender } = render(
      <CreatorPanel
        onBlueprintsChanged={onBlueprintsChanged}
        onEditCleared={onEditCleared}
      />
    )
    await waitFor(() => expect(screen.getByText("Alpha")).toBeInTheDocument())

    await userEvent.click(
      screen.getByRole("button", { name: /Reveal folder/i })
    )
    await waitFor(() => expect(notify.notifySuccess).toHaveBeenCalled())

    host.openUserBlueprintsDir.mockRejectedValueOnce(new Error("reveal"))
    await userEvent.click(
      screen.getByRole("button", { name: /Reveal folder/i })
    )
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("reveal"),
        "Couldn't open the folder"
      )
    )

    host.openUserBlueprintsDir.mockRejectedValueOnce("reveal str")
    await userEvent.click(
      screen.getByRole("button", { name: /Reveal folder/i })
    )
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("reveal str"),
        "Couldn't open the folder"
      )
    )

    await userEvent.click(screen.getByText("Create new"))
    expect(screen.getByText("save-bp")).toBeInTheDocument()
    await userEvent.click(screen.getByText("save-bp"))
    expect(onBlueprintsChanged).toHaveBeenCalled()
    await userEvent.click(screen.getByRole("button", { name: /Back/i }))

    await userEvent.click(screen.getByText("Alpha"))
    await userEvent.click(screen.getByText("del-bp"))
    await userEvent.click(screen.getByRole("button", { name: "Delete" }))
    await waitFor(() => expect(host.deleteUserBlueprint).toHaveBeenCalled())
    await waitFor(() =>
      expect(notify.notifySuccess).toHaveBeenCalledWith(
        "Alpha deleted",
        "Removed 1 file(s)"
      )
    )

    await userEvent.click(screen.getByRole("tab", { name: "LoRA" }))
    await waitFor(() => expect(screen.getByText("L1")).toBeInTheDocument())
    await userEvent.click(
      screen.getByRole("button", { name: /Reveal folder/i })
    )
    await waitFor(() => expect(host.openUserLorasDir).toHaveBeenCalled())
    await userEvent.click(screen.getByText("Create new"))
    await userEvent.click(screen.getByText("save-lora"))
    await waitFor(() =>
      expect(screen.getByText("save-lora")).toBeInTheDocument()
    )
    await userEvent.click(screen.getByRole("button", { name: /Back/i }))
    await userEvent.click(screen.getByText("L1"))
    await userEvent.click(screen.getByText("del-lora"))
    await userEvent.click(screen.getByRole("button", { name: "Delete" }))
    await waitFor(() => expect(host.deleteUserLora).toHaveBeenCalled())
    await waitFor(() =>
      expect(notify.notifySuccess).toHaveBeenCalledWith(
        "L1 deleted",
        "Removed 0 file(s); kept 1 shared"
      )
    )

    host.deleteUserLora.mockRejectedValueOnce(new Error("del fail"))
    await userEvent.click(screen.getByText("L2"))
    await userEvent.click(screen.getByText("del-lora"))
    await userEvent.click(screen.getByRole("button", { name: "Delete" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("del fail"),
        "Couldn't delete it"
      )
    )

    host.listBlueprints.mockRejectedValueOnce(new Error("bp fail"))
    host.listLoras.mockRejectedValueOnce(new Error("lora fail"))
    rerender(
      <CreatorPanel
        onBlueprintsChanged={onBlueprintsChanged}
        editBlueprintId="bp1"
        onEditCleared={onEditCleared}
      />
    )
    await waitFor(() => expect(screen.getByText("save-bp")).toBeInTheDocument())
    rerender(
      <CreatorPanel
        onBlueprintsChanged={onBlueprintsChanged}
        editBlueprintId="bp2"
        onEditCleared={onEditCleared}
      />
    )

    host.listBlueprints.mockResolvedValue([])
    host.listLoras.mockResolvedValue([])
    rerender(
      <CreatorPanel
        onBlueprintsChanged={onBlueprintsChanged}
        editBlueprintId={null}
        onEditCleared={onEditCleared}
      />
    )
    await userEvent.click(screen.getByRole("button", { name: /Back/i }))
    await waitFor(() =>
      expect(screen.getByText(/None yet/i)).toBeInTheDocument()
    )
  })

  /** A user Blueprint whose arch the app doesn't know, and two user LoRAs. */
  function mockOddLibrary() {
    host.listBlueprints.mockResolvedValue([
      {
        id: "bp-no-arch",
        name: "NoArch",
        source: "mine",
        description: "d",
        arch: "unknown-arch",
        thumbnailPath: null,
      },
    ])
    host.listLoras.mockResolvedValue([
      {
        id: "lora-empty",
        name: "Empty",
        source: "mine",
        arches: [],
        variantCount: 0,
        variantsReady: 0,
        thumbnailPath: null,
      },
      {
        id: "lora-many",
        name: "Many",
        source: "mine",
        arches: ["a", "b", "c", "d", "e"],
        variantCount: 5,
        variantsReady: 3,
        thumbnailPath: null,
      },
    ])
  }

  it("a deep link opens that Blueprint for editing, even one with an unknown arch", async () => {
    mockOddLibrary()
    const props = { onBlueprintsChanged: vi.fn(), onEditCleared: vi.fn() }
    const { rerender } = render(
      <CreatorPanel {...props} editBlueprintId="bp-no-arch" />
    )
    await waitFor(() => expect(screen.getByText("save-bp")).toBeInTheDocument())
    await userEvent.click(screen.getByRole("button", { name: /Back/i }))
    rerender(<CreatorPanel {...props} />)
    await waitFor(() => expect(screen.getByText("NoArch")).toBeInTheDocument())
  })

  it("LoRA cards show a LoRA with no model families and count the families of one with many", async () => {
    mockOddLibrary()
    render(
      <CreatorPanel onBlueprintsChanged={vi.fn()} onEditCleared={vi.fn()} />
    )
    await userEvent.click(screen.getByRole("tab", { name: "LoRA" }))
    await waitFor(() => expect(screen.getByText("Empty")).toBeInTheDocument())
    expect(await screen.findByText("5 model families")).toBeInTheDocument()

    await userEvent.click(screen.getByText("Create new"))
    expect(screen.getByText("save-lora")).toBeInTheDocument()
  })

  it("deleting a Blueprint: Cancel keeps it, a failure shows, and a file still in use is named", async () => {
    mockOddLibrary()
    const onBlueprintsChanged = vi.fn()
    render(
      <CreatorPanel
        onBlueprintsChanged={onBlueprintsChanged}
        onEditCleared={vi.fn()}
      />
    )
    await userEvent.click(await screen.findByText("NoArch"))
    await userEvent.click(screen.getAllByText("del-bp")[0]!)
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }))
    expect(host.deleteUserBlueprint).not.toHaveBeenCalled()

    host.deleteUserBlueprint.mockRejectedValueOnce(new Error("bp del"))
    await userEvent.click(screen.getAllByText("del-bp")[0]!)
    await userEvent.click(screen.getByRole("button", { name: "Delete" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("bp del"),
        "Couldn't delete it"
      )
    )

    // A file ComfyUI still holds open is reported, and the delete still completes.
    host.deleteUserBlueprint.mockResolvedValueOnce({
      removed: 1,
      kept: 0,
      skipped: 0,
      failed: ["unet/noarch.safetensors"],
    })
    await userEvent.click(screen.getAllByText("del-bp")[0]!)
    await userEvent.click(screen.getByRole("button", { name: "Delete" }))
    await waitFor(() => expect(onBlueprintsChanged).toHaveBeenCalled())
    expect(notify.notifyWarning).toHaveBeenCalledWith(
      "NoArch deleted",
      expect.stringContaining(
        "Couldn't delete 1 file still in use: unet/noarch.safetensors. They stay in your models folder."
      )
    )
  })

  it("asks before Back throws away unsaved changes", async () => {
    render(
      <CreatorPanel onBlueprintsChanged={vi.fn()} onEditCleared={vi.fn()} />
    )
    await waitFor(() => expect(screen.getByText("Alpha")).toBeInTheDocument())

    // Clean form: Back leaves straight away.
    await userEvent.click(screen.getByText("Alpha"))
    await userEvent.click(screen.getByRole("button", { name: /Back/i }))
    expect(screen.queryByText("Discard changes?")).not.toBeInTheDocument()
    await waitFor(() => expect(screen.getByText("Beta")).toBeInTheDocument())

    await userEvent.click(screen.getByText("Alpha"))
    await userEvent.click(screen.getByText("dirty-bp"))
    await waitFor(() =>
      expect(store.setUnsavedEdits).toHaveBeenLastCalledWith(true)
    )
    await userEvent.click(screen.getByRole("button", { name: /Back/i }))
    expect(await screen.findByText("Discard changes?")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Keep editing" }))
    await waitFor(() =>
      expect(screen.queryByText("Discard changes?")).not.toBeInTheDocument()
    )
    expect(screen.getByText("editing-bp1")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: /Back/i }))
    await userEvent.click(
      await screen.findByRole("button", { name: "Discard" })
    )
    await waitFor(() => expect(screen.getByText("Beta")).toBeInTheDocument())
    expect(screen.queryByText("editing-bp1")).not.toBeInTheDocument()
    await waitFor(() =>
      expect(store.setUnsavedEdits).toHaveBeenLastCalledWith(false)
    )

    // LoRA editor too.
    await userEvent.click(screen.getByRole("tab", { name: "LoRA" }))
    await waitFor(() => expect(screen.getByText("L1")).toBeInTheDocument())
    await userEvent.click(screen.getByText("L1"))
    await userEvent.click(screen.getByText("dirty-lora"))
    await userEvent.click(screen.getByRole("button", { name: /Back/i }))
    expect(await screen.findByText("Discard changes?")).toBeInTheDocument()
  })

  it("asks before a new edit target replaces unsaved changes", async () => {
    const props = { onBlueprintsChanged: vi.fn(), onEditCleared: vi.fn() }
    const { rerender } = render(
      <CreatorPanel {...props} editBlueprintId="bp1" />
    )
    await waitFor(() =>
      expect(screen.getByText("editing-bp1")).toBeInTheDocument()
    )
    await userEvent.click(screen.getByText("dirty-bp"))

    rerender(<CreatorPanel {...props} editBlueprintId="bp2" />)
    expect(await screen.findByText("Discard changes?")).toBeInTheDocument()
    expect(screen.getByText("editing-bp1")).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Discard" }))
    await waitFor(() =>
      expect(screen.getByText("editing-bp2")).toBeInTheDocument()
    )
  })

  it("says that models the user adds are the user's responsibility, on both lists", async () => {
    const note =
      "Models you add yourself are your responsibility: follow their license and the law."
    render(
      <CreatorPanel onBlueprintsChanged={vi.fn()} onEditCleared={vi.fn()} />
    )
    await screen.findByText("Alpha")
    expect(screen.getByText(note)).toBeInTheDocument()
    await userEvent.click(screen.getByRole("tab", { name: "LoRA" }))
    await screen.findByText("L1")
    expect(screen.getByText(note)).toBeInTheDocument()
  })

  it("ignores invalid tab values", async () => {
    render(
      <CreatorPanel onBlueprintsChanged={vi.fn()} onEditCleared={vi.fn()} />
    )
    await waitFor(() => expect(screen.getByText("Alpha")).toBeInTheDocument())
    await userEvent.click(screen.getByRole("button", { name: "invalid-mode" }))
    expect(screen.getByText("Alpha")).toBeInTheDocument()
  })

  it("gives each card one button, named by its heading, under the h1", async () => {
    render(
      <CreatorPanel onBlueprintsChanged={vi.fn()} onEditCleared={vi.fn()} />
    )
    const heading = await screen.findByRole("heading", {
      level: 2,
      name: "Alpha",
    })
    const card = heading.closest("article")!
    expect(within(card).getAllByRole("button")).toEqual([
      within(heading).getByRole("button", { name: "Alpha" }),
    ])
    // No heading sits inside a button (Create new included).
    for (const button of screen.getAllByRole("button")) {
      expect(within(button).queryByRole("heading")).toBeNull()
    }

    // The one button opens the card.
    await userEvent.click(within(heading).getByRole("button"))
    expect(screen.getByText("editing-bp1")).toBeInTheDocument()
  })

  it("lines the header up with the card grid, and the editor column", async () => {
    render(
      <CreatorPanel onBlueprintsChanged={vi.fn()} onEditCleared={vi.fn()} />
    )
    await screen.findByText("Alpha")
    const headerRow = () =>
      screen
        .getByRole("heading", { level: 1, name: "Creator" })
        .closest("header")!.firstElementChild!
    const grid = screen.getByText("Create new").closest(".grid")!
    const gridWidth = grid.parentElement!.className.match(/max-w-\S+/)![0]
    expect(headerRow().className).toContain(gridWidth)

    await userEvent.click(screen.getByRole("button", { name: "Alpha" }))
    expect(headerRow().className).toContain("max-w-2xl")
  })

  it("has no axe violations in the card list", async () => {
    render(
      <CreatorPanel onBlueprintsChanged={vi.fn()} onEditCleared={vi.fn()} />
    )
    await screen.findByText("Alpha")
    await expectNoAxeViolations()
    await userEvent.click(screen.getByRole("tab", { name: "LoRA" }))
    await screen.findByText("L1")
    await expectNoAxeViolations()
  })
})
