"use client"

import type { ChatAssetView, ChatMessage } from "@/lib/host"

/** Props for {@link PictureActions}. */
export type PictureActionsProps = {
  /** The message that lists the picture. */
  message: ChatMessage
  /** The picture. */
  asset: ChatAssetView
}

/**
 * The slot under each picture in the conversation, for what can be done with it: the
 * keep-untouched chip and the Image-mode hand-offs (#416), and Continue from here (#417).
 * Each adds its component here in one line. Empty for now.
 */
// eslint-disable-next-line @typescript-eslint/no-unused-vars -- the props are the slot's contract, read by what fills it
export function PictureActions(_props: PictureActionsProps) {
  return null
}
