"use client"

import { useEffect } from "react"
import { useStudioStore } from "@/components/studio/store"
import { useFullscreenGallery } from "@/components/studio/use-fullscreen-gallery"
import {
  sharedGalleryView,
  useGalleryRailProps,
} from "@/components/studio/use-gallery-rail-props"
import { FullscreenGallery } from "@/components/workspace"
import { ChatEditNote } from "./chat-model-gate"
import { Conversation } from "./conversation"
import { ChatPictureViewer } from "./picture-viewer"
import { ThreadRail, threadTitle } from "./thread-rail"

/**
 * The Chat page: the thread rail on the left and the open thread's conversation and the
 * composer in the centre. There is no Gallery rail: the rail's Gallery button (or
 * Ctrl+Shift+G) opens the full-screen image gallery over the page, where a picture
 * clicked opens large in the gallery's own viewer. A picture clicked in the
 * conversation opens large in the viewer over all of it.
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
  const rail = useGalleryRailProps()
  const fullscreen = useFullscreenGallery(true)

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
          onOpenGallery={() => fullscreen.setOpen(true)}
        />
        <main className="relative flex min-w-0 flex-1 flex-col">
          <ChatEditNote className="mx-6 mt-3 w-auto shrink-0" />
          {activeThread ? (
            <header className="shrink-0 border-b border-border px-6 py-3">
              <h2 className="truncate font-heading text-sm font-semibold">
                {threadTitle(activeThread)}
              </h2>
            </header>
          ) : null}
          <Conversation hasThread={activeId !== null} />
        </main>
      </div>

      <FullscreenGallery
        {...sharedGalleryView(rail, "Image Gallery")}
        open={fullscreen.open}
        onOpenChange={fullscreen.setOpen}
        tileSize={fullscreen.tileSize}
        onTileSizeChange={fullscreen.setTileSize}
      />
      <ChatPictureViewer />
    </>
  )
}
