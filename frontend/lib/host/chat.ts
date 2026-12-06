import type { UnlistenFn } from "@tauri-apps/api/event"
import { commands, events } from "@/lib/generated/bindings"
import type { ChatThread, ChatThreadUpdated, ChatThreadView } from "./types"

/**
 * Start an empty chat thread via `chat_create_thread`. `blueprintId` is the Image tab's
 * active Blueprint, which the thread makes new pictures with; null when there is none.
 * The thread stays untitled until its first message names it.
 */
export async function createChatThread(
  blueprintId: string | null
): Promise<ChatThread> {
  return commands.chatCreateThread(blueprintId)
}

/** The threads the thread list shows (archived ones aren't), most recently active first. */
export async function listChatThreads(): Promise<ChatThread[]> {
  return commands.chatListThreads()
}

/**
 * Thread `id` with the branch on screen, each message with its versions and pictures.
 * Rejects when the thread is gone.
 */
export async function getChatThread(id: string): Promise<ChatThreadView> {
  return commands.chatGetThread(id)
}

/**
 * Show version `messageId` of a message in thread `threadId` (the `‹ 2 / 3 ›` switcher).
 * Resolves to the thread as it now reads.
 */
export async function switchChatBranch(
  threadId: string,
  messageId: string
): Promise<ChatThreadView> {
  return commands.chatSwitchBranch(threadId, messageId)
}

/**
 * Delete thread `id` with its messages and its chat folder; its gallery pictures stay. A
 * thread that is already gone is not an error. It can't be undone, so ask first.
 */
export async function deleteChatThread(id: string): Promise<void> {
  await commands.chatDeleteThread(id)
}

/**
 * Delete message `messageId` and everything below it; gallery pictures stay. Resolves to
 * the thread as it now reads. It can't be undone, so ask first.
 */
export async function deleteChatBranch(
  messageId: string
): Promise<ChatThreadView> {
  return commands.chatDeleteBranch(messageId)
}

/**
 * Fired on `chat://thread-updated` when a thread is made, changes (its head moved, a
 * branch was deleted) or is deleted (`deleted`). Read it again, or drop it when deleted.
 */
export function onChatThreadUpdated(
  handler: (update: ChatThreadUpdated) => void
): Promise<UnlistenFn> {
  return events.chatThreadUpdated.listen((e) => handler(e.payload))
}
