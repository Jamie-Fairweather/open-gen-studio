"use client"

import { Suspense, useEffect, useSyncExternalStore } from "react"
import { useRouter, useSearchParams } from "next/navigation"
import { ChatModelGate } from "@/components/chat/chat-model-gate"
import { ChatWorkspace } from "@/components/chat/chat-workspace"
import { useStudioStore } from "@/components/studio/store"
import { chatEnabled } from "@/lib/chat/flag"

const subscribeNoop = () => () => {}

function ChatStudioBody() {
  const openChatThread = useStudioStore((s) => s.openChatThread)
  const router = useRouter()
  const searchParams = useSearchParams()
  // `/chat?thread=<id>` opens that thread (a static export can't have dynamic routes).
  const threadFromQuery = searchParams.get("thread")
  // Off while prerendering (no localStorage there), so the static page hydrates cleanly.
  const chatOn = useSyncExternalStore(subscribeNoop, chatEnabled, () => false)

  useEffect(() => {
    // Chat is off: there is no Chat tab, so its route lands on Image.
    if (!chatEnabled()) {
      router.replace("/image")
      return
    }
    if (!threadFromQuery) return
    // openChatThread shows its own failure.
    openChatThread(threadFromQuery).catch(() => {})
    router.replace("/chat")
  }, [threadFromQuery, router, openChatThread])

  return chatOn ? (
    <ChatModelGate>
      <ChatWorkspace />
    </ChatModelGate>
  ) : null
}

export default function ChatStudioPage() {
  return (
    <Suspense fallback={null}>
      <ChatStudioBody />
    </Suspense>
  )
}
