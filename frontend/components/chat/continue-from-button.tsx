"use client"

import { CornerDownRightIcon } from "lucide-react"
import { useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import type { ChatAssetView, ChatMessage } from "@/lib/host"

/** Props for {@link ContinueFromButton}. */
export type ContinueFromButtonProps = {
  /** The message that lists the picture. */
  message: ChatMessage
  /** The picture. */
  asset: ChatAssetView
}

/**
 * Continue from here, under a picture in the conversation: the next message branches from
 * this picture and works on it, even when newer pictures follow. The branch it leaves
 * stays. Pressed again, the next message follows the branch on screen as usual. Nothing
 * shows for a picture that was deleted.
 */
export function ContinueFromButton({
  message,
  asset,
}: ContinueFromButtonProps) {
  const picked = useStudioStore(
    (s) =>
      s.chatContinueFrom?.messageId === message.id &&
      s.chatContinueFrom.idx === asset.idx
  )
  const continueChatFrom = useStudioStore((s) => s.continueChatFrom)
  if (asset.deleted) return null
  return (
    <Button
      type="button"
      size="xs"
      variant={picked ? "secondary" : "ghost"}
      aria-pressed={picked}
      onClick={() =>
        continueChatFrom(
          picked ? null : { messageId: message.id, idx: asset.idx }
        )
      }
    >
      <CornerDownRightIcon />
      Continue from here
    </Button>
  )
}
