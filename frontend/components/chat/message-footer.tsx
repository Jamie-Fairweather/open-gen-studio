"use client"

import type { ChatMessageView } from "@/lib/host"
import { WhatIDid } from "./what-i-did"

/** Props for {@link MessageFooter}. */
export type MessageFooterProps = {
  /** The message, with its place among its versions and its pictures. */
  view: ChatMessageView
}

/**
 * The slot under each message, for what a message offers beyond its words and pictures:
 * the result card's "What I did" fold and reasoning (#416), and the version switcher,
 * Edit message and Retry (#417). Each adds its component here in one line.
 */
export function MessageFooter({ view }: MessageFooterProps) {
  return <WhatIDid view={view} />
}
