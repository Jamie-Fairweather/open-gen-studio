/** @vitest-environment jsdom */
import { fireEvent, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"

const spellcheckSuggestions = vi.hoisted(() =>
  vi.fn(async (_word: string) => ["fixed"])
)
const readText = vi.hoisted(() => vi.fn(async () => "clip"))
const writeText = vi.hoisted(() => vi.fn(async (_text: string) => {}))
const notifyError = vi.hoisted(() => vi.fn())

vi.mock("@/lib/generated/bindings", () => ({
  commands: { spellcheckSuggestions },
}))

vi.mock("@/lib/notify", () => ({ notifyError }))

import { isBlockedBrowserShortcut, NativeChrome } from "./native-chrome"

/** Stand-in for the browser's `insertText` command: edits the focused field like typing. */
function fakeExecCommand(command: string, _ui?: boolean, value?: string) {
  if (command === "insertText") {
    const el = document.activeElement as HTMLInputElement | HTMLTextAreaElement
    el.setRangeText(
      value ?? "",
      el.selectionStart ?? 0,
      el.selectionEnd ?? 0,
      "end"
    )
    el.dispatchEvent(new Event("input", { bubbles: true }))
  }
  return true
}

function selectText(el: Element) {
  const range = document.createRange()
  range.selectNodeContents(el)
  const selection = window.getSelection()!
  selection.removeAllRanges()
  selection.addRange(range)
}

function fireContext(el: EventTarget | null, x = 10, y = 20) {
  const event = new MouseEvent("contextmenu", {
    bubbles: true,
    cancelable: true,
    clientX: x,
    clientY: y,
  })
  Object.defineProperty(event, "target", { configurable: true, value: el })
  document.dispatchEvent(event)
}

describe("NativeChrome", () => {
  beforeEach(() => {
    spellcheckSuggestions.mockReset().mockResolvedValue(["fixed"])
    readText.mockReset().mockResolvedValue("clip")
    writeText.mockReset().mockResolvedValue(undefined)
    notifyError.mockReset()
    window.getSelection()?.removeAllRanges()
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { readText, writeText },
    })
    Object.defineProperty(document, "execCommand", {
      configurable: true,
      writable: true,
      value: vi.fn(fakeExecCommand),
    })
  })

  it("ignores non-editable targets and restricted inputs", () => {
    render(
      <>
        <NativeChrome />
        <div data-testid="div">x</div>
        <input data-testid="file" type="file" />
        <input data-testid="checkbox" type="checkbox" />
        <input data-testid="ro" readOnly defaultValue="ro" />
        <input data-testid="dis" disabled defaultValue="d" />
      </>
    )

    fireContext(screen.getByTestId("div"))
    expect(screen.queryByText("Paste")).toBeNull()
    fireContext(screen.getByTestId("file"))
    expect(screen.queryByText("Paste")).toBeNull()
    fireContext(screen.getByTestId("checkbox"))
    expect(screen.queryByText("Paste")).toBeNull()
    fireContext(screen.getByTestId("ro"))
    expect(screen.queryByText("Paste")).toBeNull()
    fireContext(screen.getByTestId("dis"))
    expect(screen.queryByText("Paste")).toBeNull()
    fireContext(null as unknown as EventTarget)
    expect(screen.queryByText("Paste")).toBeNull()
  })

  it("opens menu on text fields with suggestions, cut/copy", async () => {
    const user = userEvent.setup()
    render(
      <>
        <NativeChrome />
        <input data-testid="text" defaultValue="helo world" />
        <textarea data-testid="area" defaultValue="helo" />
        <input data-testid="pw" type="password" defaultValue="secret" />
      </>
    )

    const input = screen.getByTestId("text") as HTMLInputElement
    input.focus()
    input.setSelectionRange(0, 4)
    fireContext(input)
    expect(await screen.findByText("Paste")).toBeInTheDocument()
    await waitFor(() =>
      expect(spellcheckSuggestions).toHaveBeenCalledWith("helo")
    )
    await user.click(await screen.findByText("fixed"))
    expect(input.value).toBe("fixed world")

    // stale suggestion request ignored when word changes
    let resolveSpell!: (v: string[]) => void
    spellcheckSuggestions.mockImplementationOnce(
      () =>
        new Promise<string[]>((r) => {
          resolveSpell = r
        })
    )
    input.value = "first"
    input.setSelectionRange(0, 5)
    fireContext(input)
    input.value = "second"
    input.setSelectionRange(0, 6)
    spellcheckSuggestions.mockResolvedValueOnce(["other"])
    fireContext(input)
    resolveSpell(["stale"])
    await waitFor(() =>
      expect(spellcheckSuggestions).toHaveBeenCalledWith("second")
    )

    spellcheckSuggestions.mockClear()
    const pw = screen.getByTestId("pw") as HTMLInputElement
    pw.focus()
    pw.setSelectionRange(0, 3)
    fireContext(pw)
    await screen.findByRole("menuitem", { name: /^Paste/i })
    expect(spellcheckSuggestions).not.toHaveBeenCalled()

    const area = screen.getByTestId("area") as HTMLTextAreaElement
    area.value = "alpha beta"
    area.focus()
    area.setSelectionRange(1, 3)
    fireContext(area)
    await waitFor(() =>
      expect(spellcheckSuggestions).toHaveBeenCalledWith("alpha")
    )

    area.setSelectionRange(5, 5)
    fireContext(area)
    await waitFor(() =>
      expect(spellcheckSuggestions).toHaveBeenCalledWith("alpha")
    )

    area.value = "   "
    area.setSelectionRange(1, 1)
    fireContext(area)
    await screen.findByRole("menuitem", { name: /^Paste/i })

    area.value = ""
    area.setSelectionRange(0, 0)
    fireContext(area)
    await screen.findByRole("menuitem", { name: /^Paste/i })

    // whitespace-only selection falls through
    area.value = "  hi"
    area.setSelectionRange(0, 2)
    fireContext(area)
    await screen.findByRole("menuitem", { name: /^Paste/i })

    area.value = "abc"
    area.setSelectionRange(0, 3)
    fireContext(area)
    fireEvent.click(await screen.findByRole("menuitem", { name: /^Cut/i }))
    expect(document.execCommand).toHaveBeenCalledWith("cut")

    area.setSelectionRange(0, 3)
    fireContext(area)
    fireEvent.click(await screen.findByRole("menuitem", { name: /^Copy/i }))
    expect(document.execCommand).toHaveBeenCalledWith("copy")
  })

  it("resolves nested editable via closest()", async () => {
    render(
      <>
        <NativeChrome />
        <input data-testid="text" defaultValue="word" />
      </>
    )
    const input = screen.getByTestId("text") as HTMLInputElement
    const proxy = document.createElement("span")
    proxy.closest = ((sel: string) =>
      input.matches(sel) || input.matches(sel.split(",")[0]!.trim())
        ? input
        : null) as typeof proxy.closest
    // Prefer exact closest behavior used by the source
    proxy.closest = ((selector: string) => {
      if (selector.includes("input") || selector.includes("textarea")) {
        return input
      }
      return null
    }) as typeof proxy.closest

    input.focus()
    input.setSelectionRange(0, 4)
    fireContext(proxy)
    expect(
      await screen.findByRole("menuitem", { name: /^Paste/i })
    ).toBeTruthy()
    await waitFor(() =>
      expect(spellcheckSuggestions).toHaveBeenCalledWith("word")
    )
  })

  it("pastes through insertText so Ctrl+Z can undo it, and reports clipboard errors", async () => {
    render(
      <>
        <NativeChrome />
        <input data-testid="text" defaultValue="ab" />
      </>
    )
    const input = screen.getByTestId("text") as HTMLInputElement
    input.focus()
    input.setSelectionRange(1, 1)
    fireContext(input)
    fireEvent.click(await screen.findByRole("menuitem", { name: /^Paste/i }))
    await waitFor(() => expect(readText).toHaveBeenCalled())
    await waitFor(() => expect(input.value).toBe("aclipb"))
    expect(document.execCommand).toHaveBeenCalledWith(
      "insertText",
      false,
      "clip"
    )

    readText.mockRejectedValueOnce(new Error("denied"))
    input.setSelectionRange(1, 1)
    fireContext(input)
    fireEvent.click(await screen.findByRole("menuitem", { name: /^Paste/i }))
    await waitFor(() =>
      expect(notifyError).toHaveBeenCalledWith(
        expect.stringContaining("Ctrl+V"),
        "Paste failed"
      )
    )
    expect(input.value).toBe("aclipb")
  })

  it("sets the value directly when the engine has no insertText", async () => {
    vi.mocked(document.execCommand).mockImplementation(() => false)
    render(
      <>
        <NativeChrome />
        <input data-testid="text" defaultValue="ab" />
      </>
    )
    const input = screen.getByTestId("text") as HTMLInputElement
    input.focus()
    input.setSelectionRange(1, 1)
    fireContext(input)
    fireEvent.click(await screen.findByRole("menuitem", { name: /^Paste/i }))
    await waitFor(() => expect(input.value).toBe("aclipb"))
  })

  it("fires a paste event first so onPaste handlers can take over", async () => {
    class FakeDataTransfer {
      private data = new Map<string, string>()
      setData(type: string, value: string) {
        this.data.set(type, value)
      }
      getData(type: string) {
        return this.data.get(type) ?? ""
      }
    }
    class FakeClipboardEvent extends Event {
      clipboardData: FakeDataTransfer | null
      constructor(
        type: string,
        init: EventInit & { clipboardData?: FakeDataTransfer }
      ) {
        super(type, init)
        this.clipboardData = init.clipboardData ?? null
      }
    }
    vi.stubGlobal("DataTransfer", FakeDataTransfer)
    vi.stubGlobal("ClipboardEvent", FakeClipboardEvent)

    try {
      render(
        <>
          <NativeChrome />
          <input data-testid="text" defaultValue="ab" />
        </>
      )
      const input = screen.getByTestId("text") as HTMLInputElement
      const seen: string[] = []
      const onPaste = (event: Event) => {
        const data = (event as FakeClipboardEvent).clipboardData
        seen.push(data?.getData("text/plain") ?? "")
      }
      input.addEventListener("paste", onPaste)

      input.focus()
      input.setSelectionRange(1, 1)
      fireContext(input)
      fireEvent.click(await screen.findByRole("menuitem", { name: /^Paste/i }))
      await waitFor(() => expect(input.value).toBe("aclipb"))
      expect(seen).toEqual(["clip"])

      // A handler that cancels the paste owns it: nothing is inserted.
      input.removeEventListener("paste", onPaste)
      input.addEventListener("paste", (event) => event.preventDefault())
      vi.mocked(document.execCommand).mockClear()
      input.setSelectionRange(0, 0)
      fireContext(input)
      fireEvent.click(await screen.findByRole("menuitem", { name: /^Paste/i }))
      await waitFor(() => expect(readText).toHaveBeenCalledTimes(2))
      await Promise.resolve()
      expect(document.execCommand).not.toHaveBeenCalledWith(
        "insertText",
        false,
        "clip"
      )
      expect(input.value).toBe("aclipb")
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it("offers Copy on a toast for its title and message", async () => {
    render(
      <>
        <NativeChrome />
        <div data-slot="toast-content">
          <div data-slot="toast-title">Something went wrong</div>
          <div data-slot="toast-description">
            <span data-testid="desc">Disk is full</span>
          </div>
          <button type="button">Open logs</button>
        </div>
      </>
    )
    fireContext(screen.getByTestId("desc"))
    fireEvent.click(await screen.findByRole("menuitem", { name: /^Copy/i }))
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        "Something went wrong\nDisk is full"
      )
    )
  })

  it("offers Copy for selected read-only text under the pointer", async () => {
    render(
      <>
        <NativeChrome />
        <p data-testid="error">Model file is missing: C:\models\flux.gguf</p>
        <p data-testid="other">Somewhere else</p>
        <input data-testid="ro" readOnly defaultValue="https://example/x" />
      </>
    )

    const error = screen.getByTestId("error")
    selectText(error)
    fireContext(error)
    fireEvent.click(await screen.findByRole("menuitem", { name: /^Copy/i }))
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        "Model file is missing: C:\\models\\flux.gguf"
      )
    )

    // Right-clicking away from the selection shows nothing, like a browser.
    selectText(error)
    fireContext(screen.getByTestId("other"))
    expect(screen.queryByRole("menuitem", { name: /^Copy/i })).toBeNull()

    // Read-only fields: Copy the selected part, no Paste.
    const ro = screen.getByTestId("ro") as HTMLInputElement
    ro.focus()
    ro.setSelectionRange(0, 5)
    fireContext(ro)
    fireEvent.click(await screen.findByRole("menuitem", { name: /^Copy/i }))
    expect(screen.queryByRole("menuitem", { name: /^Paste/i })).toBeNull()
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("https"))

    writeText.mockRejectedValueOnce(new Error("denied"))
    selectText(error)
    fireContext(error)
    fireEvent.click(await screen.findByRole("menuitem", { name: /^Copy/i }))
    await waitFor(() =>
      expect(notifyError).toHaveBeenCalledWith(
        expect.stringContaining("Ctrl+C"),
        "Copy failed"
      )
    )
  })

  it("handles spellcheck failure, dragstart, and menu dismiss", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {})
    spellcheckSuggestions.mockRejectedValueOnce(new Error("nope"))

    render(
      <>
        <NativeChrome />
        <input data-testid="text" defaultValue="typo" />
        <div data-testid="drag">drag</div>
      </>
    )

    const input = screen.getByTestId("text") as HTMLInputElement
    input.focus()
    input.setSelectionRange(0, 4)
    fireContext(input)
    await waitFor(() => expect(warn).toHaveBeenCalled())

    const drag = new Event("dragstart", { bubbles: true, cancelable: true })
    screen.getByTestId("drag").dispatchEvent(drag)
    expect(drag.defaultPrevented).toBe(true)

    const okDrag = new Event("dragstart", { bubbles: true, cancelable: true })
    input.dispatchEvent(okDrag)
    expect(okDrag.defaultPrevented).toBe(false)

    fireContext(input)
    await screen.findByRole("menuitem", { name: /^Paste/i })
    // dismiss via onOpenChange(false)
    fireEvent.click(document.body)
  })

  /** A focused textarea holding `text`, with `start`..`end` selected, right-clicked. */
  function rightClickArea(text: string, start: number, end: number) {
    const area = screen.getByTestId("area") as HTMLTextAreaElement
    area.value = text
    area.focus()
    area.setSelectionRange(start, end)
    fireContext(area)
    return area
  }

  it("spell check looks up the whole word around a part-selected one", async () => {
    render(
      <>
        <NativeChrome />
        <textarea data-testid="area" defaultValue="" />
      </>
    )
    rightClickArea("hello world", 1, 4)
    await waitFor(() =>
      expect(spellcheckSuggestions).toHaveBeenCalledWith("hello")
    )
  })

  it("a selection of only the space after a word looks up that word", async () => {
    render(
      <>
        <NativeChrome />
        <textarea data-testid="area" defaultValue="" />
      </>
    )
    rightClickArea("word next", 4, 5)
    await waitFor(() =>
      expect(spellcheckSuggestions).toHaveBeenCalledWith("word")
    )
  })

  it("suggestions still show for the word that was right-clicked after the text changes", async () => {
    render(
      <>
        <NativeChrome />
        <textarea data-testid="area" defaultValue="" />
      </>
    )
    spellcheckSuggestions.mockResolvedValueOnce(["other"])
    const area = rightClickArea("typo", 0, 4)
    area.value = "changed"
    area.setSelectionRange(0, 7)
    await waitFor(() =>
      expect(spellcheckSuggestions).toHaveBeenCalledWith("typo")
    )
    expect(await screen.findByRole("menuitem", { name: "other" })).toBeTruthy()
  })

  it("with nothing selected, Cut is off and Paste is offered", async () => {
    render(
      <>
        <NativeChrome />
        <input data-testid="text" defaultValue="ab" />
      </>
    )
    const input = screen.getByTestId("text") as HTMLInputElement
    input.focus()
    input.setSelectionRange(1, 1)
    fireContext(input)
    const cut = await screen.findByRole("menuitem", { name: /^Cut/i })
    expect(cut).toHaveAttribute("aria-disabled", "true")
    const paste = await screen.findByRole("menuitem", { name: /^Paste/i })
    expect(paste).not.toHaveAttribute("aria-disabled", "true")
  })

  it("uses null selection indices and textarea suggestion replace", async () => {
    render(
      <>
        <NativeChrome />
        <input data-testid="text" defaultValue="ab" />
        <textarea data-testid="area" defaultValue="fixme" />
      </>
    )

    const input = screen.getByTestId("text") as HTMLInputElement
    Object.defineProperty(input, "selectionStart", {
      configurable: true,
      get: () => null,
    })
    Object.defineProperty(input, "selectionEnd", {
      configurable: true,
      get: () => null,
    })
    input.focus()
    fireContext(input)
    await screen.findByRole("menuitem", { name: /^Paste/i })

    const area = screen.getByTestId("area") as HTMLTextAreaElement
    area.focus()
    area.setSelectionRange(0, 5)
    fireContext(area)
    await waitFor(() =>
      expect(spellcheckSuggestions).toHaveBeenCalledWith("fixme")
    )
    fireEvent.click(await screen.findByRole("menuitem", { name: "fixed" }))
    expect(area.value).toBe("fixed")
    // Spelling fixes are undoable edits too.
    expect(document.execCommand).toHaveBeenCalledWith(
      "insertText",
      false,
      "fixed"
    )
  })
})

describe("isBlockedBrowserShortcut", () => {
  const key = (k: string, mods: Partial<KeyboardEvent> = {}) => ({
    key: k,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    ...mods,
  })

  it("blocks reload, print and find", () => {
    for (const event of [
      key("F5"),
      key("F5", { ctrlKey: true }),
      key("BrowserRefresh"),
      key("r", { ctrlKey: true }),
      key("R", { ctrlKey: true }),
      key("p", { ctrlKey: true }),
      key("f", { ctrlKey: true }),
      key("F3"),
      key("g", { ctrlKey: true }),
      key("G", { ctrlKey: true }),
    ]) {
      expect(isBlockedBrowserShortcut(event), JSON.stringify(event)).toBe(true)
    }
  })

  it("leaves typing, editing and AltGr letters alone", () => {
    for (const event of [
      key("r"),
      key("f"),
      key("c", { ctrlKey: true }),
      key("v", { ctrlKey: true }),
      key("z", { ctrlKey: true }),
      key("a", { ctrlKey: true }),
      key("r", { ctrlKey: true, altKey: true }),
      key("F11"),
    ]) {
      expect(isBlockedBrowserShortcut(event), JSON.stringify(event)).toBe(false)
    }
  })
})

describe("NativeChrome shortcuts", () => {
  function press(init: KeyboardEventInit) {
    const event = new KeyboardEvent("keydown", {
      bubbles: true,
      cancelable: true,
      ...init,
    })
    document.body.dispatchEvent(event)
    return event
  }

  it("blocks reload, print and find in release builds", () => {
    vi.stubEnv("NODE_ENV", "production")
    try {
      const { unmount } = render(<NativeChrome />)
      expect(press({ key: "F5" }).defaultPrevented).toBe(true)
      expect(press({ key: "r", ctrlKey: true }).defaultPrevented).toBe(true)
      expect(press({ key: "p", ctrlKey: true }).defaultPrevented).toBe(true)
      expect(press({ key: "f", ctrlKey: true }).defaultPrevented).toBe(true)
      expect(press({ key: "c", ctrlKey: true }).defaultPrevented).toBe(false)

      // Still blocked when a component stops the keydown from bubbling.
      const stop = (event: Event) => event.stopPropagation()
      document.body.addEventListener("keydown", stop)
      expect(press({ key: "f", ctrlKey: true }).defaultPrevented).toBe(true)
      document.body.removeEventListener("keydown", stop)

      unmount()
      expect(press({ key: "F5" }).defaultPrevented).toBe(false)
    } finally {
      vi.unstubAllEnvs()
    }
  })

  it("keeps reload available in dev builds", () => {
    render(<NativeChrome />)
    expect(press({ key: "F5" }).defaultPrevented).toBe(false)
    expect(press({ key: "r", ctrlKey: true }).defaultPrevented).toBe(false)
  })
})
