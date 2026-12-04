/**
 * Full-screen modal covers (first-run setup, data-folder move). While one is open,
 * everything else on the page is `inert` — not clickable, not focusable, hidden from
 * screen readers — and Tab wraps inside the cover. Covers stack: the newest open one
 * wins, and closing it hands the page back to the one below.
 *
 * Toasts stay live on purpose: setup errors and "Can't close yet" show there. The
 * page is marked when a cover opens or closes, not watched: a popup portalled in later
 * (a context menu on a setup field) belongs to the cover, since the studio behind it
 * can't be used to open one.
 */

/** Body-level elements a cover never makes inert. */
const KEEP_SELECTOR = '[data-slot^="toast-portal"]'

const SKIP_TAGS = new Set(["SCRIPT", "STYLE", "TEMPLATE", "LINK", "META"])

const TABBABLE_SELECTOR = [
  "a[href]",
  "area[href]",
  "button:not([disabled])",
  "input:not([disabled]):not([type='hidden'])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  "iframe",
  "[contenteditable='true']",
  "[tabindex]",
].join(",")

type Layer = {
  element: HTMLElement
  /** Focused element when the layer opened; focus returns there on close. */
  returnFocus: Element | null
  onKeyDown: (event: KeyboardEvent) => void
}

const stack: Layer[] = []
/** Elements this module made inert (others may be inert for their own reasons). */
const madeInert = new Set<Element>()

function release() {
  for (const element of madeInert) element.removeAttribute("inert")
  madeInert.clear()
}

/** Make everything outside the top layer inert, walking up to `<body>`. */
function apply() {
  release()
  const top = stack.at(-1)
  if (!top) return
  let node: Element = top.element
  while (node.parentElement && node !== document.body) {
    for (const sibling of Array.from(node.parentElement.children)) {
      if (
        sibling === node ||
        SKIP_TAGS.has(sibling.tagName) ||
        sibling.hasAttribute("inert") ||
        sibling.matches(KEEP_SELECTOR)
      ) {
        continue
      }
      sibling.setAttribute("inert", "")
      madeInert.add(sibling)
    }
    node = node.parentElement
  }
}

/** Elements Tab can reach inside `root`, in DOM order. */
export function tabbableIn(root: HTMLElement): HTMLElement[] {
  return Array.from(
    root.querySelectorAll<HTMLElement>(TABBABLE_SELECTOR)
  ).filter(
    (el) =>
      el.tabIndex >= 0 &&
      !el.closest("[inert]") &&
      !el.closest("[hidden]") &&
      el.getAttribute("aria-hidden") !== "true"
  )
}

function wrapTab(layer: Layer, event: KeyboardEvent) {
  if (event.key !== "Tab" || stack.at(-1) !== layer) return
  const active = document.activeElement
  const inside = active instanceof Node && layer.element.contains(active)
  // Focus on a toast or a popup handles its own Tab; only lost focus is pulled back.
  const lost = !active || active === document.body
  if (!inside && !lost) return
  const tabbable = tabbableIn(layer.element)
  const first = tabbable[0]
  const last = tabbable.at(-1)
  if (!first || !last) {
    // Nothing to tab to: keep focus on the cover itself.
    event.preventDefault()
    layer.element.focus({ preventScroll: true })
    return
  }
  if (event.shiftKey && (active === first || !inside)) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && (active === last || !inside)) {
    event.preventDefault()
    first.focus()
  }
}

/** Focus `layer` unless focus is already inside it. */
function focusInto(layer: Layer, preferred: Element | null) {
  const active = document.activeElement
  if (active instanceof Node && layer.element.contains(active)) return
  if (
    preferred instanceof HTMLElement &&
    preferred.isConnected &&
    layer.element.contains(preferred)
  ) {
    preferred.focus({ preventScroll: true })
    return
  }
  layer.element.focus({ preventScroll: true })
}

/**
 * Open `element` as the top modal cover: the rest of the page turns inert, focus moves
 * into it (unless already there) and Tab wraps inside. `element` should be focusable
 * (`tabIndex={-1}`) and labelled. Call the returned function to close it; that hands the
 * page back to the layer below, or restores focus to where it was before.
 */
export function openModalLayer(element: HTMLElement): () => void {
  const layer: Layer = {
    element,
    returnFocus: document.activeElement,
    onKeyDown: (event) => wrapTab(layer, event),
  }
  document.addEventListener("keydown", layer.onKeyDown)
  stack.push(layer)
  apply()
  focusInto(layer, null)

  let closed = false
  return () => {
    if (closed) return
    closed = true
    document.removeEventListener("keydown", layer.onKeyDown)
    const index = stack.indexOf(layer)
    const wasTop = index === stack.length - 1
    if (index >= 0) stack.splice(index, 1)
    apply()
    if (!wasTop) return
    const below = stack.at(-1)
    if (below) {
      focusInto(below, layer.returnFocus)
    } else if (
      layer.returnFocus instanceof HTMLElement &&
      layer.returnFocus.isConnected &&
      !layer.returnFocus.closest("[inert]")
    ) {
      layer.returnFocus.focus({ preventScroll: true })
    }
  }
}
