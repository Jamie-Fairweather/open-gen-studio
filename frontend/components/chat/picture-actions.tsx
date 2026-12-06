"use client"

import type { ChatAssetView, ChatMessage } from "@/lib/host"
import { ResultCardActions } from "./result-card"

/** Props for {@link PictureActions}. */
export type PictureActionsProps = {
  /** The message that lists the picture. */
  message: ChatMessage
  /** The picture. */
  asset: ChatAssetView
}

/**
 * The slot under each picture in the conversation, for what can be done with it: the
 * Image-mode hand-offs (#416; the keep-untouched chip sits with the picture in its result
 * card), and Continue from here (#417). Each adds its component here in one line.
 */
export function PictureActions({ asset }: PictureActionsProps) {
  return <ResultCardActions asset={asset} />
}
