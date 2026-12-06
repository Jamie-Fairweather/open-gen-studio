"use client"

import { useEffect, useRef, useState, type KeyboardEvent } from "react"
import { Button } from "@/components/ui/button"
import { Textarea } from "@/components/ui/textarea"

/** Props for {@link EditMessageForm}. */
export type EditMessageFormProps = {
  /** The message's words as they are now. */
  initialText: string
  /** The message has pictures, so it may be sent with no words. */
  hasPictures: boolean
  /** Send the new words; resolves to false when they weren't sent, so the form stays. */
  onSend: (text: string) => Promise<boolean>
  /** Close the form: after sending, on Cancel or on Escape. */
  onClose: () => void
}

/**
 * Edit message: the user's words in a box to rewrite. Send adds the new words as a version
 * beside the old message (the old one and its replies stay) and starts the turn that
 * answers it. Enter sends, Shift+Enter starts a new line and Escape cancels.
 */
export function EditMessageForm({
  initialText,
  hasPictures,
  onSend,
  onClose,
}: EditMessageFormProps) {
  const [text, setText] = useState(initialText)
  const [sending, setSending] = useState(false)
  const fieldRef = useRef<HTMLTextAreaElement>(null)
  const trimmed = text.trim()
  // The same words again would only repeat the message: Retry its reply for that.
  const canSend =
    !sending &&
    trimmed !== initialText.trim() &&
    (trimmed !== "" || hasPictures)

  // The user just chose Edit message: put the cursor after their words.
  useEffect(() => {
    const field = fieldRef.current
    if (!field) return
    field.focus()
    field.setSelectionRange(field.value.length, field.value.length)
  }, [])

  async function send() {
    if (!canSend) return
    setSending(true)
    try {
      if (await onSend(trimmed)) onClose()
    } finally {
      setSending(false)
    }
  }

  function onKeyDown(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (e.nativeEvent.isComposing) return
    if (e.key === "Escape") {
      e.preventDefault()
      onClose()
    } else if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault()
      // send shows its own failure.
      send().catch(() => {})
    }
  }

  return (
    <form
      aria-label="Edit message"
      className="flex w-full max-w-[80%] flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault()
        // send shows its own failure.
        send().catch(() => {})
      }}
    >
      <Textarea
        aria-label="Edit your message"
        ref={fieldRef}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={onKeyDown}
        rows={2}
      />
      <div className="flex justify-end gap-2">
        <Button type="button" size="sm" variant="outline" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" size="sm" disabled={!canSend}>
          Send
        </Button>
      </div>
    </form>
  )
}
