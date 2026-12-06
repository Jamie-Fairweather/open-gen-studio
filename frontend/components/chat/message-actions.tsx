"use client"

import { PencilIcon, RotateCcwIcon, Trash2Icon } from "lucide-react"
import { useState } from "react"
import { useStudioStore } from "@/components/studio/store"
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
import { WithTooltip } from "@/components/ui/tooltip"
import { isTurnActive, threadTurnRunning } from "@/lib/chat/turn-state"
import type { ChatMessageView } from "@/lib/host"
import { cn } from "@/lib/utils"
import { BranchSwitcher } from "./branch-switcher"
import { EditMessageForm } from "./edit-message-form"

/** Props for {@link MessageActions}. */
export type MessageActionsProps = {
  /** The message, with its place among its versions. */
  view: ChatMessageView
}

/**
 * Branching under a message: the `‹ 2 / 3 ›` switcher when it has other versions, then,
 * on hover or focus, Edit message on the user's own messages, Retry on a finished reply,
 * and Delete this version (asks first, since it can't be undone) when there are others to
 * fall back on. Edit and Retry add a version beside the old one, so nothing is lost. All of
 * it waits while a turn runs in the thread.
 */
export function MessageActions({ view }: MessageActionsProps) {
  const running = useStudioStore((s) => threadTurnRunning(s.chatThreadView))
  const showChatBranch = useStudioStore((s) => s.showChatBranch)
  const retryChatReply = useStudioStore((s) => s.retryChatReply)
  const reviseChatMessage = useStudioStore((s) => s.reviseChatMessage)
  const removeChatBranch = useStudioStore((s) => s.removeChatBranch)
  const [editing, setEditing] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const { message } = view
  const mine = message.role === "user"

  if (editing) {
    return (
      <EditMessageForm
        initialText={message.content}
        hasPictures={view.assets.some((a) => a.role === "input")}
        onSend={(text) => reviseChatMessage(message.id, text)}
        onClose={() => setEditing(false)}
      />
    )
  }

  const canRetry = message.role === "assistant" && !isTurnActive(message.status)
  const canDelete = view.siblingIds.length > 1

  return (
    <div className={cn("flex items-center gap-1", mine && "flex-row-reverse")}>
      <BranchSwitcher
        view={view}
        disabled={running}
        onShow={(id) => {
          // showChatBranch shows its own failure.
          showChatBranch(id).catch(() => {})
        }}
      />
      <div className="flex items-center gap-0.5 opacity-0 transition-opacity group-focus-within/message:opacity-100 group-hover/message:opacity-100 focus-within:opacity-100 motion-reduce:transition-none">
        {mine ? (
          <WithTooltip label="Edit message">
            <Button
              type="button"
              size="icon-xs"
              variant="ghost"
              aria-label="Edit message"
              disabled={running}
              onClick={() => setEditing(true)}
            >
              <PencilIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {canRetry ? (
          <WithTooltip label="Retry">
            <Button
              type="button"
              size="icon-xs"
              variant="ghost"
              aria-label="Retry"
              disabled={running}
              onClick={() => {
                // retryChatReply shows its own failure.
                retryChatReply(message.id).catch(() => {})
              }}
            >
              <RotateCcwIcon />
            </Button>
          </WithTooltip>
        ) : null}
        {canDelete ? (
          <WithTooltip label="Delete this version">
            <Button
              type="button"
              size="icon-xs"
              variant="ghost"
              aria-label="Delete this version"
              disabled={running}
              onClick={() => setConfirming(true)}
            >
              <Trash2Icon />
            </Button>
          </WithTooltip>
        ) : null}
      </div>

      <AlertDialog open={confirming} onOpenChange={setConfirming}>
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete this version?</AlertDialogTitle>
            <AlertDialogDescription>
              This deletes this version of the {mine ? "message" : "reply"} and
              everything after it. The other versions stay, and its pictures
              stay in the gallery. It can&apos;t be undone.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                // removeChatBranch shows its own failure.
                removeChatBranch(message.id).catch(() => {})
              }}
            >
              Delete
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </div>
  )
}
