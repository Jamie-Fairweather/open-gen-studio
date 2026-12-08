"use client"

import { ImagesIcon, MessageSquarePlusIcon, Trash2Icon } from "lucide-react"
import { useState } from "react"
import { SIDE_RAIL_BG } from "@/components/shell"
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import { WithTooltip } from "@/components/ui/tooltip"
import {
  FULLSCREEN_GALLERY_KEYS,
  FULLSCREEN_GALLERY_KEYS_LABEL,
} from "@/components/workspace/gallery-panel"
import type { ChatThread } from "@/lib/host"
import { cn } from "@/lib/utils"

/** Width of the thread rail on the Chat page. */
export const THREAD_RAIL_WIDTH = "min(16rem, 30vw)"

/** What the rail calls a thread that has no title yet (its first message names it). */
export const UNTITLED_THREAD = "Untitled chat"

/** A thread's name in the rail and the conversation header. */
export function threadTitle(thread: Pick<ChatThread, "title">): string {
  return thread.title.trim() || UNTITLED_THREAD
}

/** Props for {@link ThreadRail}. */
export type ThreadRailProps = {
  /** The threads, most recently active first. */
  threads: ChatThread[]
  /** The list has loaded; until then the empty note stays hidden. */
  loaded: boolean
  /** The open thread, marked in the list. */
  activeId: string | null
  /** Start a new thread. */
  onNew: () => void
  /** Open thread `id`. */
  onOpen: (id: string) => void
  /** Delete thread `id`, once the user has confirmed. */
  onDelete: (id: string) => void
  /** Open the full-screen gallery. */
  onOpenGallery: () => void
}

/**
 * Chat's left rail: New chat, then the thread list, with a Gallery button pinned under
 * it. A row opens its thread; its bin asks before deleting, since a deleted thread can't
 * be brought back. Gallery opens the full-screen gallery (Chat has no Gallery rail).
 */
export function ThreadRail({
  threads,
  loaded,
  activeId,
  onNew,
  onOpen,
  onDelete,
  onOpenGallery,
}: ThreadRailProps) {
  const [confirming, setConfirming] = useState<ChatThread | null>(null)

  return (
    <aside
      aria-label="Chats"
      className={cn(
        "flex h-full shrink-0 flex-col border-r border-border",
        SIDE_RAIL_BG
      )}
      style={{ width: THREAD_RAIL_WIDTH }}
    >
      <div className="flex shrink-0 items-center justify-between gap-2 px-4 pt-4 pb-3">
        <h2 className="font-heading text-sm font-semibold">Chats</h2>
        <Button type="button" size="sm" variant="outline" onClick={onNew}>
          <MessageSquarePlusIcon />
          New chat
        </Button>
      </div>
      <ScrollArea className="min-h-0 flex-1">
        {loaded && threads.length === 0 ? (
          <p className="px-4 py-2 text-xs text-muted-foreground">
            No chats yet. Start one with New chat.
          </p>
        ) : (
          <ul className="flex flex-col gap-0.5 px-2 pb-4">
            {threads.map((thread) => {
              const active = thread.id === activeId
              const title = threadTitle(thread)
              return (
                <li
                  key={thread.id}
                  className={cn(
                    "group/thread relative flex items-center rounded-md transition-colors",
                    active ? "bg-accent" : "hover:bg-accent/50"
                  )}
                >
                  <button
                    type="button"
                    aria-current={active ? "page" : undefined}
                    className={cn(
                      "min-w-0 flex-1 truncate rounded-md py-1.5 ps-2.5 pe-9 text-start text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring",
                      active ? "font-medium text-foreground" : "text-foreground"
                    )}
                    onClick={() => onOpen(thread.id)}
                  >
                    {title}
                  </button>
                  <WithTooltip label="Delete chat">
                    <Button
                      type="button"
                      size="icon-xs"
                      variant="ghost"
                      aria-label={`Delete ${title}`}
                      className="absolute end-1 opacity-0 group-focus-within/thread:opacity-100 group-hover/thread:opacity-100 focus-visible:opacity-100"
                      onClick={() => setConfirming(thread)}
                    >
                      <Trash2Icon />
                    </Button>
                  </WithTooltip>
                </li>
              )
            })}
          </ul>
        )}
      </ScrollArea>
      <div className="shrink-0 border-t border-border p-2">
        <WithTooltip
          label={`Open the gallery (${FULLSCREEN_GALLERY_KEYS_LABEL})`}
        >
          <Button
            type="button"
            size="sm"
            variant="ghost"
            className="w-full justify-start"
            aria-keyshortcuts={FULLSCREEN_GALLERY_KEYS}
            onClick={onOpenGallery}
          >
            <ImagesIcon />
            Gallery
          </Button>
        </WithTooltip>
      </div>

      <AlertDialog
        open={confirming !== null}
        onOpenChange={(open) => {
          if (!open) setConfirming(null)
        }}
      >
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete this chat?</AlertDialogTitle>
            <AlertDialogDescription>
              {confirming
                ? `This deletes “${threadTitle(confirming)}” and its messages. Its pictures stay in the gallery. It can't be undone.`
                : ""}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                if (confirming) onDelete(confirming.id)
              }}
            >
              Delete
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </aside>
  )
}
