import type { UnlistenFn } from "@tauri-apps/api/event"
import { commands, events } from "@/lib/generated/bindings"
import type {
  ChatImageInput,
  ChatMessageUpdated,
  ChatPictureRef,
  ChatThread,
  ChatThreadUpdated,
  ChatThreadView,
  ChatTurnStarted,
  InstallModelPart,
} from "./types"

/** What one Send carries to `chat_send_message`. */
export type ChatSendRequest = {
  /** The thread to send in; null starts a new thread. */
  threadId: string | null
  /** The message it follows; null (or left out) follows the thread's head. */
  parentId?: string | null
  /** The user's words. */
  text: string
  /** Pictures dropped, pasted or picked from the Gallery, in order. */
  images: ChatImageInput[]
  /** "Continue from here": branch from this picture and make it the latest one. */
  continueFrom?: ChatPictureRef | null
  /** The Blueprint this message approves, when it answers a licence question. */
  approvedBlueprintId?: string | null
  /**
   * The Image tab's active Blueprint, for a new thread (`threadId` null) to fall back on
   * when the last model picked in Chat can't be used.
   */
  imageBlueprintId?: string | null
}

/**
 * Start an empty chat thread via `chat_create_thread`. It starts on the last model picked
 * in Chat while that can edit, else on `blueprintId` (the Image tab's active Blueprint;
 * null when there is none) when it can, else on the first installed one that can. The
 * thread stays untitled until its first message names it.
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
 * Send a message and start the turn that answers it (`chat_send_message`). Dropped or
 * pasted files are copied into the thread's folder by the host. Resolves as soon as the
 * turn starts; it reports on `chat://message-updated` and the job events after that.
 */
export async function sendChatMessage(
  req: ChatSendRequest
): Promise<ChatTurnStarted> {
  return commands.chatSendMessage(
    req.threadId,
    req.parentId ?? null,
    req.text,
    req.images,
    req.continueFrom ?? null,
    req.approvedBlueprintId ?? null,
    req.imageBlueprintId ?? null
  )
}

/** Retry reply `messageId`: a new reply beside it, and a turn that writes it. */
export async function retryChatMessage(
  messageId: string
): Promise<ChatTurnStarted> {
  return commands.chatRetry(messageId)
}

/** Edit user message `messageId` to say `text`: a new message beside it, and its turn. */
export async function editChatMessage(
  messageId: string,
  text: string
): Promise<ChatTurnStarted> {
  return commands.chatEditMessage(messageId, text)
}

/**
 * Stop thread `threadId`'s running turn (`chat_stop`): the chat model or the picture being
 * made is cancelled with the turn's waiting jobs. Pictures already made stay. Resolves
 * with nothing to do when no turn is running.
 */
export async function stopChatTurn(threadId: string): Promise<void> {
  await commands.chatStop(threadId)
}

/** Whether Chat's model thinks before it answers (one switch for every thread). */
export async function getChatThinking(): Promise<boolean> {
  return commands.chatGetThinking()
}

/** Turn Chat's thinking on or off; the host keeps it across restarts. */
export async function setChatThinking(on: boolean): Promise<void> {
  await commands.chatSetThinking(on)
}

/** The last model picked in Chat's composer, which new chats start with; null before any. */
export async function getChatLastBlueprint(): Promise<string | null> {
  return commands.chatGetLastBlueprint()
}

/**
 * Pick `blueprintId` in the composer's model picker (`chat_set_thread_blueprint`): thread
 * `threadId` uses it from its next message on, and new chats start with it. With
 * `threadId` null (no chat open) only new chats do. The host refuses a Blueprint that
 * isn't installed or can't edit, and a thread whose turn is running.
 */
export async function setChatThreadBlueprint(
  threadId: string | null,
  blueprintId: string
): Promise<void> {
  await commands.chatSetThreadBlueprint(threadId, blueprintId)
}

/**
 * The Blueprint the composer offers to install when no installed one can edit, for thread
 * `threadId` (null: no chat open), picked like an Edit's Install card; null when one that
 * can edit is installed or the Catalog lists none.
 */
export async function getChatEditInstall(
  threadId: string | null
): Promise<InstallModelPart | null> {
  return commands.chatEditBlueprintToInstall(threadId)
}

/**
 * Fired on `chat://message-updated` once per step of a running turn (never per token):
 * the message as it now reads. Its pictures come with a fresh `chat_get_thread`.
 */
export function onChatMessageUpdated(
  handler: (update: ChatMessageUpdated) => void
): Promise<UnlistenFn> {
  return events.chatMessageUpdated.listen((e) => handler(e.payload))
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
