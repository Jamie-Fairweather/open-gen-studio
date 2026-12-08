"use client"

import { CopyIcon, PencilIcon, RotateCcwIcon, Trash2Icon } from "lucide-react"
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
import { copyText as copyToClipboard } from "@/lib/clipboard"
import { isConversationPicture } from "@/lib/chat/picture-handles"
import { isTurnActive, threadTurnRunning } from "@/lib/chat/turn-state"
import type { ChatMessageView } from "@/lib/host"
import { cn } from "@/lib/utils"
import { BranchSwitcher } from "./branch-switcher"
import { EditMessageForm } from "./edit-message-form"

/** Props for {@link RetryButton}. */
export type RetryButtonProps = {
  /** The reply to retry. */
  messageId: string
  /** The button's size: `icon-xs` beside the version switcher, `icon-sm` under a picture. */
  size: "icon-xs" | "icon-sm"
}

/**
 * Retry a finished reply: a new reply beside the old one, so nothing is lost. It waits
 * while a turn runs in the thread.
 */
export function RetryButton({ messageId, size }: RetryButtonProps) {
  const running = useStudioStore((s) => threadTurnRunning(s.chatThreadView))
  const retryChatReply = useStudioStore((s) => s.retryChatReply)
  return (
    <WithTooltip label="Retry">
      <Button
        type="button"
        size={size}
        variant="ghost"
        aria-label="Retry"
        disabled={running}
        onClick={() => {
          // retryChatReply shows its own failure.
          retryChatReply(messageId).catch(() => {})
        }}
      >
        <RotateCcwIcon />
      </Button>
    </WithTooltip>
  )
}

/** Props for {@link MessageActions}. */
export type MessageActionsProps = {
  /** The message, with its place among its versions. */
  view: ChatMessageView
  /** A finished reply's words, for its Copy button; null (or left out) for no Copy. */
  copyText?: string | null
}

/**
 * Branching under a message: the `‹ 2 / 3 ›` switcher when it has other versions, then,
 * on hover or focus, Copy on a finished reply with words (it copies them all), Edit
 * message on the user's own messages, Retry on a finished reply without pictures (a
 * reply's pictures carry Retry in their own row), and Delete this version (asks first,
 * since it can't be undone) when there are others to fall back on.
 * Edit and Retry add a version beside the old one, so nothing is lost. All of it but Copy
 * waits while a turn runs in the thread. Nothing at all when none of it applies, so the
 * conversation stays tight.
 */
export function MessageActions({ view, copyText }: MessageActionsProps) {
  const running = useStudioStore((s) => threadTurnRunning(s.chatThreadView))
  const showChatBranch = useStudioStore((s) => s.showChatBranch)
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

  const canRetry =
    message.role === "assistant" &&
    !isTurnActive(message.status) &&
    !view.assets.some(isConversationPicture)
  const canDelete = view.siblingIds.length > 1
  if (!mine && !copyText && !canRetry && !canDelete) return null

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
        {copyText ? (
          <WithTooltip label="Copy">
            <Button
              type="button"
              size="icon-xs"
              variant="ghost"
              aria-label="Copy"
              onClick={() => {
                // copyToClipboard says "Copied", or that the clipboard refused.
                copyToClipboard(copyText).catch(() => {})
              }}
            >
              <CopyIcon />
            </Button>
          </WithTooltip>
        ) : null}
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
          <RetryButton messageId={message.id} size="icon-xs" />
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
