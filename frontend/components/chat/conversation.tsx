"use client"

import { MessagesSquareIcon } from "lucide-react"
import { useEffect, useRef } from "react"
import { useStudioStore } from "@/components/studio/store"
import { pictureHandles } from "@/lib/chat/picture-handles"
import { threadTurnRunning } from "@/lib/chat/turn-state"
import { Composer } from "./composer"
import { Message } from "./message"

/** Props for {@link Conversation}. */
export type ConversationProps = {
  /** A thread is open (its messages may still be loading). */
  hasThread: boolean
}

/**
 * The centre of the Chat page: the open thread's branch, first message first, and the
 * composer under it. Pictures fill the centre column and text stays small around them
 * (the Stage Center Rule, with the chat's pictures as the artwork). It follows the newest
 * message as the turn writes it. With no thread open, Send starts a new one.
 */
export function Conversation({ hasThread }: ConversationProps) {
  const view = useStudioStore((s) => s.chatThreadView)
  const thinking = useStudioStore((s) => s.chatThinking)
  const loadChatThinking = useStudioStore((s) => s.loadChatThinking)
  const submitChatMessage = useStudioStore((s) => s.submitChatMessage)
  const stopChat = useStudioStore((s) => s.stopChat)
  const endRef = useRef<HTMLDivElement>(null)

  const messages = view?.messages ?? []
  const handles = pictureHandles(messages)
  const running = threadTurnRunning(view)
  const last = messages.at(-1)
  // Changes whenever the newest message grows: a new message, new words, a new picture
  // or a new status.
  const tail = last
    ? `${messages.length}:${last.message.id}:${last.message.status}:${last.message.content.length}:${last.assets.length}`
    : ""

  useEffect(() => {
    // loadChatThinking shows its own failure.
    if (thinking === null) loadChatThinking().catch(() => {})
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per visit
  }, [])

  useEffect(() => {
    if (tail) endRef.current?.scrollIntoView?.({ block: "end" })
  }, [tail])

  return (
    <>
      <section
        aria-label="Conversation"
        className="min-h-0 flex-1 overflow-y-auto"
      >
        {messages.length > 0 ? (
          <div className="mx-auto flex max-w-3xl flex-col gap-8 px-6 py-6">
            {messages.map((m) => (
              <Message key={m.message.id} view={m} handles={handles} />
            ))}
            <div ref={endRef} />
          </div>
        ) : hasThread ? (
          <div className="flex h-full items-center justify-center p-6">
            <p className="text-sm text-muted-foreground">
              {view ? "No messages yet." : "Opening the chat…"}
            </p>
          </div>
        ) : (
          <div className="flex h-full flex-col items-center justify-center gap-2 p-6 text-center">
            <MessagesSquareIcon
              aria-hidden
              className="size-6 text-muted-foreground"
            />
            <p className="text-sm text-muted-foreground">
              Start a new chat, or open one from the list.
            </p>
          </div>
        )}
      </section>
      <Composer
        running={running}
        onSend={submitChatMessage}
        onStop={() => {
          // stopChat shows its own failure.
          stopChat().catch(() => {})
        }}
      />
    </>
  )
}
