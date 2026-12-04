/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it } from "vitest"
import { openModalLayer, tabbableIn } from "./modal-layer"

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Record<string, string> = {},
  children: HTMLElement[] = []
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag)
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v)
  for (const child of children) node.append(child)
  return node
}

function cover(label: string) {
  const first = el("button", { "data-testid": `${label}-first` })
  const last = el("button", { "data-testid": `${label}-last` })
  const root = el("div", { role: "dialog", tabindex: "-1" }, [first, last])
  return { root, first, last }
}

function pressTab(shiftKey = false) {
  const event = new KeyboardEvent("keydown", {
    key: "Tab",
    shiftKey,
    bubbles: true,
    cancelable: true,
  })
  ;(document.activeElement ?? document.body).dispatchEvent(event)
  return event
}

describe("openModalLayer", () => {
  let studio: HTMLElement
  let generate: HTMLButtonElement
  let toasts: HTMLElement
  const closers: Array<() => void> = []

  function open(root: HTMLElement) {
    const close = openModalLayer(root)
    closers.push(close)
    return close
  }

  beforeEach(() => {
    generate = el("button")
    studio = el("main", {}, [generate])
    toasts = el("div", { "data-slot": "toast-portal" })
    document.body.append(studio, toasts)
  })

  afterEach(() => {
    for (const close of closers.splice(0)) close()
    document.body.replaceChildren()
  })

  it("makes the rest of the page inert, keeps toasts live, and undoes it on close", () => {
    const { root } = cover("setup")
    // Nested one level down, like a React root container.
    const app = el("div", {}, [root, el("aside")])
    document.body.append(app)
    generate.focus()

    const close = open(root)
    expect(studio).toHaveAttribute("inert")
    expect(app.querySelector("aside")).toHaveAttribute("inert")
    expect(app).not.toHaveAttribute("inert")
    expect(toasts).not.toHaveAttribute("inert")
    expect(root).toHaveFocus()

    close()
    expect(studio).not.toHaveAttribute("inert")
    expect(app.querySelector("aside")).not.toHaveAttribute("inert")
    expect(generate).toHaveFocus()
  })

  it("leaves elements that were already inert alone", () => {
    studio.setAttribute("inert", "")
    const { root } = cover("setup")
    document.body.append(root)
    const close = open(root)
    close()
    expect(studio).toHaveAttribute("inert")
  })

  it("lets the newest cover win and hands the page back when it closes", () => {
    const setup = cover("setup")
    const move = cover("move")
    document.body.append(setup.root, move.root)

    open(setup.root)
    setup.last.focus()
    const closeMove = open(move.root)
    expect(setup.root).toHaveAttribute("inert")
    expect(move.root).not.toHaveAttribute("inert")
    expect(move.root).toHaveFocus()

    closeMove()
    expect(setup.root).not.toHaveAttribute("inert")
    expect(move.root).toHaveAttribute("inert")
    expect(studio).toHaveAttribute("inert")
    // Focus goes back to where it was in the cover below.
    expect(setup.last).toHaveFocus()
  })

  it("wraps Tab inside the top cover", () => {
    const { root, first, last } = cover("setup")
    document.body.append(root)
    open(root)

    last.focus()
    expect(pressTab().defaultPrevented).toBe(true)
    expect(first).toHaveFocus()

    expect(pressTab(true).defaultPrevented).toBe(true)
    expect(last).toHaveFocus()

    // Mid-cover Tab is left to the browser.
    first.focus()
    expect(pressTab().defaultPrevented).toBe(false)
  })

  it("pulls focus back in when Tab starts outside the cover", () => {
    const { root, first } = cover("setup")
    document.body.append(root)
    open(root)
    document.body.focus()
    ;(document.activeElement as HTMLElement | null)?.blur()
    pressTab()
    expect(first).toHaveFocus()
  })

  it("leaves popups portalled in later alone (they belong to the cover)", () => {
    const { root } = cover("setup")
    document.body.append(root)
    open(root)
    const contextMenu = el("div")
    document.body.append(contextMenu)
    expect(contextMenu).not.toHaveAttribute("inert")
  })
})

describe("tabbableIn", () => {
  it("skips disabled, negative-tabindex, inert and hidden controls", () => {
    const ok = el("button")
    const root = el("div", {}, [
      ok,
      el("button", { disabled: "" }),
      el("button", { tabindex: "-1" }),
      el("div", { inert: "" }, [el("button")]),
      el("div", { hidden: "" }, [el("input")]),
    ])
    expect(tabbableIn(root)).toEqual([ok])
  })
})
