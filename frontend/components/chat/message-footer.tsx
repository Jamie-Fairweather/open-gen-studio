"use client"

import type { ChatMessageView } from "@/lib/host"

/** Props for {@link MessageFooter}. */
export type MessageFooterProps = {
  /** The message, with its place among its versions and its pictures. */
  view: ChatMessageView
}

/**
 * The slot under each message, for what a message offers beyond its words and pictures:
 * the result card's "What I did" fold and reasoning (#416), and the version switcher,
 * Edit message and Retry (#417). Each adds its component here in one line. Empty for now.
 */
// eslint-disable-next-line @typescript-eslint/no-unused-vars -- the props are the slot's contract, read by what fills it
export function MessageFooter(_props: MessageFooterProps) {
  return null
}
