"use client"

import { MessagesSquareIcon } from "lucide-react"
import { useEffect, useRef } from "react"
import { useStudioStore } from "@/components/studio/store"
import { ScrollArea } from "@/components/ui/scroll-area"
import { pictureHandles } from "@/lib/chat/picture-handles"
import { threadTurnRunning } from "@/lib/chat/turn-state"
import { Composer } from "./composer"
import { Message } from "./message"

/** Props for {@link Conversation}. */
export type ConversationProps = {
  /** A thread is open (its messages may still be loading). */
  hasThread: boolean
}

/** How close to the bottom (in px) still counts as reading the newest message. */
const FOLLOW_SLACK = 48

/**
 * The centre of the Chat page, read like a chat: the open thread's branch, first message
 * first, with your messages on the right and the replies on the left, and the composer
 * under it at the same width. Pictures stay modest so a message, its reply and the
 * composer fit on one screen. A new message (yours after Send, or the reply starting)
 * scrolls to the bottom; while the reply grows and its pictures load, the newest message
 * stays in view unless the user scrolled up to read. With no thread open, Send starts a
 * new one.
 */
export function Conversation({ hasThread }: ConversationProps) {
  const view = useStudioStore((s) => s.chatThreadView)
  const thinking = useStudioStore((s) => s.chatThinking)
  const loadChatThinking = useStudioStore((s) => s.loadChatThinking)
  const loadChatLastBlueprint = useStudioStore((s) => s.loadChatLastBlueprint)
  const submitChatMessage = useStudioStore((s) => s.submitChatMessage)
  const stopChat = useStudioStore((s) => s.stopChat)
  // The ScrollArea's viewport: the element that scrolls.
  const scrollRef = useRef<HTMLDivElement>(null)
  // The user is at the bottom, so growth below keeps the newest message in view.
  const following = useRef(true)

  const messages = view?.messages ?? []
  const handles = pictureHandles(messages)
  const running = threadTurnRunning(view)
  const threadId = view?.thread.id ?? null
  const count = messages.length
  const last = messages.at(-1)
  // Changes whenever the newest message grows: new words, a new picture or a new status.
  const tail = last
    ? `${last.message.id}:${last.message.status}:${last.message.content.length}:${last.assets.length}`
    : ""

  function toBottom() {
    const el = scrollRef.current
    if (el) el.scrollTop = el.scrollHeight
  }

  useEffect(() => {
    // loadChatThinking shows its own failure.
    if (thinking === null) loadChatThinking().catch(() => {})
    // The model a new chat starts with, for the picker. Shows its own failure.
    loadChatLastBlueprint().catch(() => {})
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per visit
  }, [])

  // A new message, or another thread: go to the bottom and follow it.
  useEffect(() => {
    following.current = true
    toBottom()
  }, [count, threadId])

  // The newest message grew: keep it in view, unless the user scrolled up.
  useEffect(() => {
    if (following.current) toBottom()
  }, [tail])

  return (
    <>
      <ScrollArea
        className="min-h-0 flex-1"
        // The empty notes centre themselves in the whole height.
        fill={messages.length === 0}
        viewportRef={scrollRef}
        viewportProps={{
          role: "region",
          "aria-label": "Conversation",
          onScroll: (e) => {
            const el = e.currentTarget
            following.current =
              el.scrollHeight - el.scrollTop - el.clientHeight <= FOLLOW_SLACK
          },
        }}
        // A picture that finished loading grew the conversation after the scroll.
        onLoadCapture={() => {
          if (following.current) toBottom()
        }}
      >
        {messages.length > 0 ? (
          <div className="mx-auto flex max-w-3xl flex-col gap-5 px-6 py-5">
            {messages.map((m) => (
              <Message key={m.message.id} view={m} handles={handles} />
            ))}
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
      </ScrollArea>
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
