"use client"

import * as React from "react"
import {
  ContextMenu,
  ContextMenuItem,
  ContextMenuPopup,
  ContextMenuSeparator,
  ContextMenuShortcut,
} from "@/components/ui/context-menu"
import { commands } from "@/lib/generated/bindings"
import { notifyError } from "@/lib/notify"

type TextField = HTMLInputElement | HTMLTextAreaElement

type WordRange = {
  start: number
  end: number
  word: string
}

type FieldMenu = {
  kind: "field"
  field: TextField
  range: WordRange | null
  suggestions: string[]
  canCutCopy: boolean
}

type SelectionMenu = {
  kind: "selection"
  text: string
}

type MenuState = { x: number; y: number } & (FieldMenu | SelectionMenu)

function isEditableTarget(target: EventTarget | null): TextField | null {
  if (!(target instanceof HTMLElement)) {
    return null
  }

  if (target instanceof HTMLTextAreaElement) {
    return target
  }

  if (target instanceof HTMLInputElement) {
    const type = target.type
    if (
      [
        "button",
        "checkbox",
        "color",
        "file",
        "hidden",
        "image",
        "radio",
        "range",
        "reset",
        "submit",
      ].includes(type)
    ) {
      return null
    }
    return target
  }

  const nested = target.closest("textarea, input")
  if (
    nested instanceof HTMLTextAreaElement ||
    nested instanceof HTMLInputElement
  ) {
    return isEditableTarget(nested)
  }

  return null
}

/** Text the user has selected under the pointer (errors, paths, seeds), or null. */
function selectedTextAt(target: EventTarget | null): string | null {
  const selection = window.getSelection()
  if (!selection || selection.isCollapsed) {
    return null
  }
  const text = selection.toString()
  if (!text.trim()) {
    return null
  }
  // Like a browser: offer Copy only when right-clicking on the selection itself.
  if (!(target instanceof Node)) {
    return null
  }
  for (let i = 0; i < selection.rangeCount; i += 1) {
    if (selection.getRangeAt(i).intersectsNode(target)) {
      return text
    }
  }
  return null
}

/**
 * Title and message of the toast under the pointer. Toasts can't hold a text selection
 * (dragging swipes them away), so right-click Copy is how an error toast gets copied.
 */
function toastTextAt(target: EventTarget | null): string | null {
  if (!(target instanceof Element)) {
    return null
  }
  const content = target.closest('[data-slot="toast-content"]')
  if (!content) {
    return null
  }
  const text = ["toast-title", "toast-description"]
    .map((slot) =>
      content.querySelector(`[data-slot="${slot}"]`)?.textContent?.trim()
    )
    .filter(Boolean)
    .join("\n")
  return text || null
}

/** Selected text in a read-only field (a model URL, a path), or null. */
function readOnlySelection(field: TextField): string | null {
  if (
    field.disabled ||
    (field instanceof HTMLInputElement && field.type === "password")
  ) {
    return null
  }
  const start = field.selectionStart ?? 0
  const end = field.selectionEnd ?? start
  const text = field.value.slice(start, end)
  return text.trim() ? text : null
}

function wordAtCaret(field: TextField): WordRange | null {
  const value = field.value
  if (!value) {
    return null
  }

  let start = field.selectionStart ?? 0
  let end = field.selectionEnd ?? start

  if (start !== end) {
    const word = value.slice(start, end).trim()
    if (word) {
      // Expand to full word if selection is mid-token.
      while (start > 0 && /[^\s.,;:!?()[\]{}"'`…]/.test(value[start - 1]!)) {
        start -= 1
      }
      while (end < value.length && /[^\s.,;:!?()[\]{}"'`…]/.test(value[end]!)) {
        end += 1
      }
      return { start, end, word: value.slice(start, end) }
    }
  }

  // If caret sits on whitespace after a word (common after typing), step back.
  if (
    start > 0 &&
    /\s/.test(value[start] ?? " ") &&
    /[^\s]/.test(value[start - 1]!)
  ) {
    start -= 1
  }

  while (start > 0 && /[^\s.,;:!?()[\]{}"'`…]/.test(value[start - 1]!)) {
    start -= 1
  }
  end = start
  while (end < value.length && /[^\s.,;:!?()[\]{}"'`…]/.test(value[end]!)) {
    end += 1
  }

  const word = value.slice(start, end)
  if (!word) {
    return null
  }
  return { start, end, word }
}

/** Last resort when the engine has no `insertText` command: set the value directly. */
function setFieldValue(field: TextField, next: string, caret: number) {
  const proto =
    field instanceof HTMLTextAreaElement
      ? HTMLTextAreaElement.prototype
      : HTMLInputElement.prototype
  const descriptor = Object.getOwnPropertyDescriptor(proto, "value")
  descriptor?.set?.call(field, next)
  field.dispatchEvent(new Event("input", { bubbles: true }))
  field.setSelectionRange(caret, caret)
  field.focus()
}

/**
 * Put `text` into the field over `range` (or the current selection) the way typing does:
 * `insertText` keeps the edit on the browser's undo stack (Ctrl+Z works) and fires the
 * usual `beforeinput` / `input` events, so React `onChange` sees it.
 */
function insertText(
  field: TextField,
  text: string,
  range?: { start: number; end: number }
) {
  field.focus()
  // Some input types (number, email) have no selection API; keep their native caret.
  if (range && field.selectionStart !== null) {
    field.setSelectionRange(range.start, range.end)
  }
  if (document.execCommand("insertText", false, text)) {
    return
  }
  const start = field.selectionStart ?? 0
  const end = field.selectionEnd ?? start
  const next = field.value.slice(0, start) + text + field.value.slice(end)
  setFieldValue(field, next, start + text.length)
}

function replaceWord(field: TextField, range: WordRange, suggestion: string) {
  insertText(field, suggestion, range)
}

/**
 * Fire a `paste` event at the field, as Ctrl+V would, so `onPaste` handlers run.
 * Returns false when a handler cancelled it and took care of the paste itself.
 */
function dispatchPaste(field: TextField, text: string): boolean {
  let event: Event
  try {
    const clipboardData = new DataTransfer()
    clipboardData.setData("text/plain", text)
    event = new ClipboardEvent("paste", {
      bubbles: true,
      cancelable: true,
      clipboardData,
    })
  } catch {
    // No ClipboardEvent / DataTransfer in this engine: insert without the event.
    return true
  }
  return field.dispatchEvent(event)
}

function pasteClipboard(field: TextField) {
  // navigator.clipboard is missing outside a secure context; that is a failure too.
  Promise.resolve()
    .then(() => navigator.clipboard.readText())
    .then(
      (text) => {
        if (!text) return
        field.focus()
        if (dispatchPaste(field, text)) {
          insertText(field, text)
        }
      },
      () =>
        notifyError(
          "Couldn't read the clipboard. Press Ctrl+V to paste instead.",
          "Paste failed"
        )
    )
}

function copySelection(text: string) {
  Promise.resolve()
    .then(() => navigator.clipboard.writeText(text))
    .catch(() =>
      notifyError(
        "Couldn't copy to the clipboard. Press Ctrl+C instead.",
        "Copy failed"
      )
    )
}

/**
 * Browser shortcuts that make no sense in the desktop app and are blocked in release
 * builds: reload (F5, Ctrl+R, Ctrl+Shift+R) would drop unsaved work and running state,
 * print (Ctrl+P) prints the app shell, and find (Ctrl+F, Ctrl+G, F3) opens the browser's
 * find bar. AltGr (Ctrl+Alt) is left alone so typing accented letters still works.
 */
export function isBlockedBrowserShortcut(
  event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey">
): boolean {
  const key = event.key.toLowerCase()
  if (key === "f5" || key === "f3" || key === "browserrefresh") {
    return true
  }
  if (!(event.ctrlKey || event.metaKey) || event.altKey) {
    return false
  }
  return key === "r" || key === "p" || key === "f" || key === "g"
}

/**
 * Strip native browser chrome. Editable fields get a coss context menu (spelling, cut,
 * copy, paste); selected read-only text and toasts get Copy; browser-only shortcuts are
 * blocked in release builds.
 */
function NativeChrome() {
  const [menu, setMenu] = React.useState<MenuState | null>(null)
  const requestIdRef = React.useRef(0)

  React.useEffect(() => {
    function onContextMenu(event: MouseEvent) {
      event.preventDefault()

      const field = isEditableTarget(event.target)
      if (!field || field.disabled || field.readOnly) {
        const text = field
          ? readOnlySelection(field)
          : (selectedTextAt(event.target) ?? toastTextAt(event.target))
        setMenu(
          text
            ? { kind: "selection", x: event.clientX, y: event.clientY, text }
            : null
        )
        return
      }

      field.focus()
      const range = wordAtCaret(field)
      const canCutCopy =
        (field.selectionStart ?? 0) !== (field.selectionEnd ?? 0)
      const requestId = ++requestIdRef.current

      setMenu({
        kind: "field",
        x: event.clientX,
        y: event.clientY,
        field,
        range,
        suggestions: [],
        canCutCopy,
      })

      const word = range?.word
      if (
        !word ||
        (field instanceof HTMLInputElement && field.type === "password")
      ) {
        return
      }

      void commands
        .spellcheckSuggestions(word)
        .then((suggestions) => {
          if (requestIdRef.current !== requestId) {
            return
          }
          setMenu((current) =>
            current?.kind === "field" && current.range?.word === word
              ? { ...current, suggestions }
              : current
          )
        })
        .catch((error: unknown) => {
          console.warn("[spellcheck]", error)
        })
    }

    function onDragStart(event: DragEvent) {
      if (isEditableTarget(event.target)) {
        return
      }
      event.preventDefault()
    }

    document.addEventListener("contextmenu", onContextMenu)
    document.addEventListener("dragstart", onDragStart)

    return () => {
      document.removeEventListener("contextmenu", onContextMenu)
      document.removeEventListener("dragstart", onDragStart)
    }
  }, [])

  React.useEffect(() => {
    // Dev builds keep F5 / Ctrl+R for quick reloads while working on the app.
    if (process.env.NODE_ENV !== "production") {
      return
    }

    function onKeyDown(event: KeyboardEvent) {
      if (isBlockedBrowserShortcut(event)) {
        event.preventDefault()
      }
    }

    // Capture phase on window, so a component that stops the keydown from bubbling
    // (menus, comboboxes) can't let the browser shortcut through.
    window.addEventListener("keydown", onKeyDown, true)
    return () => window.removeEventListener("keydown", onKeyDown, true)
  }, [])

  // Keep ContextMenu unmounted while idle — Base UI menu roots are not free.
  if (!menu) {
    return null
  }

  const anchor = {
    getBoundingClientRect: () =>
      DOMRect.fromRect({ x: menu.x, y: menu.y, width: 0, height: 0 }),
  }

  return (
    <ContextMenu
      open
      onOpenChange={(next) => {
        if (!next) {
          setMenu(null)
        }
      }}
    >
      <ContextMenuPopup
        align="start"
        anchor={anchor}
        positionerClassName="z-(--z-context-menu)"
        side="bottom"
        sideOffset={4}
      >
        {menu.kind === "selection" ? (
          <ContextMenuItem
            closeOnClick
            onClick={() => copySelection(menu.text)}
          >
            Copy
            <ContextMenuShortcut>Ctrl+C</ContextMenuShortcut>
          </ContextMenuItem>
        ) : (
          <FieldMenuItems menu={menu} />
        )}
      </ContextMenuPopup>
    </ContextMenu>
  )
}

function FieldMenuItems({ menu }: { menu: FieldMenu }) {
  return (
    <>
      {menu.suggestions.map((suggestion) => (
        <ContextMenuItem
          key={suggestion}
          closeOnClick
          onClick={() => {
            if (menu.range) {
              replaceWord(menu.field, menu.range, suggestion)
            }
          }}
        >
          {suggestion}
        </ContextMenuItem>
      ))}
      {menu.suggestions.length > 0 ? <ContextMenuSeparator /> : null}
      <ContextMenuItem
        closeOnClick
        disabled={!menu.canCutCopy}
        onClick={() => {
          menu.field.focus()
          document.execCommand("cut")
        }}
      >
        Cut
        <ContextMenuShortcut>Ctrl+X</ContextMenuShortcut>
      </ContextMenuItem>
      <ContextMenuItem
        closeOnClick
        disabled={!menu.canCutCopy}
        onClick={() => {
          menu.field.focus()
          document.execCommand("copy")
        }}
      >
        Copy
        <ContextMenuShortcut>Ctrl+C</ContextMenuShortcut>
      </ContextMenuItem>
      <ContextMenuItem closeOnClick onClick={() => pasteClipboard(menu.field)}>
        Paste
        <ContextMenuShortcut>Ctrl+V</ContextMenuShortcut>
      </ContextMenuItem>
    </>
  )
}

export { NativeChrome }
