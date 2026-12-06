import type { ChatStatus, ChatThreadView } from "@/lib/host"

/** True while a message's turn hasn't ended: it waits for the queue or is running. */
export function isTurnActive(status: ChatStatus): boolean {
  return status === "pending" || status === "running"
}

/**
 * True while a turn in the branch on screen is still going, so the composer offers Stop
 * instead of Send.
 */
export function threadTurnRunning(view: ChatThreadView | null): boolean {
  return Boolean(view?.messages.some((m) => isTurnActive(m.message.status)))
}
