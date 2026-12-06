"use client"

import {
  ChevronLeftIcon,
  ChevronRightIcon,
  ImagesIcon,
  MessagesSquareIcon,
} from "lucide-react"
import { useEffect } from "react"
import { SIDE_RAIL_WIDTH, SideRailHandle } from "@/components/shell"
import { selectStageInsetRight } from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import {
  sharedGalleryView,
  useGalleryRailProps,
} from "@/components/studio/use-gallery-rail-props"
import { GalleryPanel } from "@/components/workspace"
import { ChatEditNote } from "./chat-model-gate"
import { ThreadRail, threadTitle } from "./thread-rail"

/**
 * The Chat page: the thread rail on the left, the open thread's conversation in the centre
 * and the image Gallery rail on the right. The conversation itself and its composer come
 * with the conversation view; for now the centre names the open thread.
 */
export function ChatWorkspace() {
  const threads = useStudioStore((s) => s.chatThreads)
  const loaded = useStudioStore((s) => s.chatThreadsLoaded)
  const activeId = useStudioStore((s) => s.activeChatThreadId)
  const view = useStudioStore((s) => s.chatThreadView)
  const loadChatThreads = useStudioStore((s) => s.loadChatThreads)
  const openChatThread = useStudioStore((s) => s.openChatThread)
  const startChatThread = useStudioStore((s) => s.startChatThread)
  const removeChatThread = useStudioStore((s) => s.removeChatThread)
  const insetRight = useStudioSelector(selectStageInsetRight)
  const rail = useGalleryRailProps()
  const { gallery } = rail

  // Load the list the first time Chat opens; thread events keep it fresh after that.
  useEffect(() => {
    // loadChatThreads shows its own failure.
    if (!loaded) loadChatThreads().catch(() => {})
  }, [loaded, loadChatThreads])

  // The rail's row while the open thread's own read is still on its way.
  const activeThread =
    view?.thread ?? threads.find((t) => t.id === activeId) ?? null

  return (
    <>
      <div className="absolute inset-0 flex">
        <ThreadRail
          threads={threads}
          loaded={loaded}
          activeId={activeId}
          onNew={() => {
            // startChatThread shows its own failure.
            startChatThread().catch(() => {})
          }}
          onOpen={(id) => {
            // openChatThread shows its own failure.
            openChatThread(id).catch(() => {})
          }}
          onDelete={(id) => {
            // removeChatThread shows its own failure.
            removeChatThread(id).catch(() => {})
          }}
        />
        <main
          className="relative flex min-w-0 flex-1 flex-col transition-[margin] duration-300 ease-out motion-reduce:transition-none"
          style={{ marginRight: insetRight }}
        >
          <ChatEditNote className="mx-6 mt-3 w-auto shrink-0" />
          {activeThread ? (
            <>
              <header className="shrink-0 border-b border-border px-6 py-3">
                <h2 className="truncate font-heading text-sm font-semibold">
                  {threadTitle(activeThread)}
                </h2>
              </header>
              <div className="flex min-h-0 flex-1 items-center justify-center p-6">
                <p className="text-sm text-muted-foreground">
                  No messages yet.
                </p>
              </div>
            </>
          ) : (
            <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
              <MessagesSquareIcon
                aria-hidden
                className="size-6 text-muted-foreground"
              />
              <p className="text-sm text-muted-foreground">
                Start a new chat, or open one from the list.
              </p>
            </div>
          )}
        </main>
      </div>

      <SideRailHandle
        side="right"
        open={gallery.open}
        offset={SIDE_RAIL_WIDTH}
        count={gallery.total}
        icon={<ImagesIcon className="size-3.5 opacity-90" />}
        onClick={() => gallery.setOpen(!gallery.open)}
        aria-label={gallery.open ? "Close gallery" : "Open gallery"}
        tooltip={gallery.open ? "Close gallery" : "Open gallery"}
      >
        {gallery.open ? (
          <ChevronRightIcon className="size-4 opacity-70" />
        ) : (
          <ChevronLeftIcon className="size-4 opacity-70" />
        )}
      </SideRailHandle>
      <GalleryPanel
        {...sharedGalleryView(rail, "Image Gallery")}
        open={gallery.open}
      />
    </>
  )
}
