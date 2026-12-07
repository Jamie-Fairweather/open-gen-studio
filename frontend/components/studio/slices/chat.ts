import type { StateCreator } from "zustand"
import {
  createChatThread,
  deleteChatBranch,
  deleteGalleryItems,
  deleteChatThread,
  editChatMessage,
  getChatThinking,
  getChatThread,
  listChatThreads,
  retryChatMessage,
  sendChatMessage,
  setChatThinking,
  stopChatTurn,
  switchChatBranch,
  type ChatImageInput,
  type ChatJobRef,
  type ChatMessageUpdated,
  type ChatPictureRef,
  type ChatThread,
  type ChatThreadUpdated,
  type ChatThreadView,
  type ChatTurnStarted,
  type JobKind,
  type JobProgress,
  type JobStage,
  type JobStatus,
  type JobUpdated,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import type { StudioStore } from "../studio-store-types"
import { computeActiveSelectedId, computeTabBlueprints } from "./tab-compute"

/** One toast for a failed thread-list load, so retries replace it instead of stacking. */
const THREADS_TOAST_ID = "chat-threads"

/** What the Edit pill puts in an empty composer, for the user to say what to change. */
export const EDIT_PICTURE_TEXT = "Edit this picture: "

/** No thread open: nothing on screen, nothing to continue from and no picture shown large. */
const CLOSED = {
  activeChatThreadId: null,
  chatThreadView: null,
  chatContinueFrom: null,
  chatViewing: null,
} satisfies Partial<ChatSlice>

/**
 * Where one Job a chat turn queued stands, from its `jobs://progress` and `jobs://updated`
 * events: what the conversation shows while the turn runs (Thinking…, Making… with steps
 * and a live preview). It leaves the store once the Job ends; the thread then holds the
 * result.
 */
export type ChatJobLive = {
  jobId: string
  kind: JobKind
  /** The message whose turn queued it; null for a chat model turn sent without a marker. */
  chat: ChatJobRef | null
  status: JobStatus
  /** The latest progress stage; null before the first progress event. */
  stage: JobStage | null
  /** The latest progress line. */
  message: string
  /** Sampler step (or tokens written) of the latest `step` event. */
  step: number | null
  /** Most steps (or tokens) of the latest `step` event. */
  max: number | null
  /** The latest live-preview frame. */
  previewPath: string | null
  /**
   * Counts preview frames. The host writes each frame to the same file, so the screen
   * adds this to the frame's URL to load the new one.
   */
  previewRev: number
}

/** What one Send carries from the composer. */
export type ChatDraft = {
  /** The user's words. */
  text: string
  /** Pictures dropped, pasted, uploaded or picked from the Gallery, in order. */
  images: ChatImageInput[]
  /** "Continue from here": branch from this picture. */
  continueFrom?: ChatPictureRef | null
  /** The Blueprint the message approves, when it answers a licence question. */
  approvedBlueprintId?: string | null
}

/**
 * Chat mode's part of the studio store: the thread list, the open thread with the branch
 * on screen, and where the Jobs chat turns queued stand (`host-listeners-chat.ts` sends
 * their events here; the Image screens never see them).
 */
export type ChatSlice = {
  /** The thread rail's list, most recently active first. */
  chatThreads: ChatThread[]
  /** The list has loaded once; until then thread events don't refresh it. */
  chatThreadsLoaded: boolean
  /** The open thread; null when none is open. */
  activeChatThreadId: string | null
  /**
   * The open thread with the branch on screen; null while it loads or when none is open.
   * Only ever the view of `activeChatThreadId`.
   */
  chatThreadView: ChatThreadView | null
  /** Running chat Jobs by job id. */
  chatJobs: Record<string, ChatJobLive>
  /** Chat's thinking switch, as the host keeps it; null until it has been read. */
  chatThinking: boolean | null
  /**
   * "Continue from here": the picture the next Send in the open thread branches from; null
   * when Send follows the branch on screen. Sent once, and dropped when its message leaves
   * the branch on screen or another thread opens.
   */
  chatContinueFrom: ChatPictureRef | null
  /** Pick the picture the next Send continues from; null follows the branch on screen. */
  continueChatFrom: (picture: ChatPictureRef | null) => void
  /**
   * Text for the composer to take next (the Edit pill's {@link EDIT_PICTURE_TEXT}), with a
   * count that goes up each time, so the same text asked for twice still lands. Null until
   * something asks.
   */
  chatComposerFill: { text: string; seq: number } | null
  /**
   * The Edit pill on a picture: the next Send continues from `picture` (Continue from
   * here), and the composer gets "Edit this picture: " and the focus.
   */
  editChatPicture: (picture: ChatPictureRef) => void
  /** The picture of the open thread shown large in the viewer; null when none is. */
  chatViewing: ChatPictureRef | null
  /** Show `picture` large in the viewer; null closes it. */
  viewChatPicture: (picture: ChatPictureRef | null) => void
  /**
   * Delete a chat picture from the library (the screens confirm first): it goes to the
   * Recycle Bin like a Gallery delete, and the host's `gallery://deleted` event turns it
   * into its "deleted" placeholder in the thread. Shows its own failure.
   */
  deleteChatPicture: (galleryItemId: string) => Promise<void>
  /** Read the thinking switch from the host. Shows its own failure. */
  loadChatThinking: () => Promise<void>
  /**
   * Turn thinking on or off. The switch moves at once and moves back when the host
   * refuses (shown as a toast).
   */
  changeChatThinking: (on: boolean) => Promise<void>
  /**
   * Send `draft` in the open thread, or in a new thread (then opened) when none is open.
   * Resolves to true once the turn started; false when the host refused (shown as a
   * toast), so the composer keeps the draft.
   */
  submitChatMessage: (draft: ChatDraft) => Promise<boolean>
  /** Stop the open thread's running turn (`chat_stop`). Shows its own failure. */
  stopChat: () => Promise<void>
  /** Load the thread list. Shows its own failure. */
  loadChatThreads: () => Promise<void>
  /**
   * Open thread `id` (null closes the open one) and read its branch on screen. A thread
   * that can't be read is closed again. Shows its own failure.
   */
  openChatThread: (id: string | null) => Promise<void>
  /**
   * Start a thread with the Image tab's active Blueprint and open it. Resolves to the new
   * thread, or null when the host refused (shown as a toast).
   */
  startChatThread: () => Promise<ChatThread | null>
  /** Delete thread `id` for good (the screens confirm first). Shows its own failure. */
  removeChatThread: (id: string) => Promise<void>
  /**
   * Show version `messageId` of a message in the open thread (the `‹ 2 / 3 ›` switcher).
   * Shows its own failure.
   */
  showChatBranch: (messageId: string) => Promise<void>
  /**
   * Retry reply `messageId`: a new reply beside it, and the turn that writes it. The old
   * reply stays. Resolves to true once the turn started; false when the host refused
   * (shown as a toast).
   */
  retryChatReply: (messageId: string) => Promise<boolean>
  /**
   * Edit the user's message `messageId` to say `text`: a new message beside it, and the
   * turn that answers it. The old message and its replies stay. Resolves to true once the
   * turn started; false when the host refused (shown as a toast), so the edit stays open.
   */
  reviseChatMessage: (messageId: string, text: string) => Promise<boolean>
  /**
   * Delete message `messageId` and everything below it, for good (the screens confirm
   * first). The open thread then shows the version before it (else the one after), or the
   * branch the host moved to when it had no other version. Shows its own failure.
   */
  removeChatBranch: (messageId: string) => Promise<void>
  /** A `chat://thread-updated` event: refresh the list and the open thread, or drop it. */
  handleChatThreadUpdated: (update: ChatThreadUpdated) => void
  /**
   * A `chat://message-updated` event: the open thread shows the message as it now reads
   * at once, then reads the thread again for the pictures it lists.
   */
  handleChatMessageUpdated: (update: ChatMessageUpdated) => void
  /**
   * A `gallery://deleted` event: when the open thread lists that picture, read it again so
   * the picture turns into its "deleted" placeholder. The host sends no thread event for it.
   */
  handleChatGalleryDeleted: (galleryItemId: string) => void
  /** A `jobs://progress` event of a Job Chat queued (`isChatJob`). */
  handleChatJobProgress: (p: JobProgress) => void
  /** A `jobs://updated` event of a Job Chat queued (`isChatJob`). */
  handleChatJobUpdate: (job: JobUpdated) => void
}

/** True for a job status that ends the job. */
export function isTerminalJobStatus(status: JobStatus): boolean {
  return status === "completed" || status === "failed" || status === "cancelled"
}

/** Zustand slice: Chat mode. */
export const createChatSlice: StateCreator<StudioStore, [], [], ChatSlice> = (
  set,
  get
) => {
  // Each read bumps its counter, so an answer that a newer read overtook is dropped.
  let listSeq = 0
  let viewSeq = 0
  let thinkingSeq = 0

  /** Thread `id` with its threads row first in the list, or added at the top. */
  function withThread(threads: ChatThread[], thread: ChatThread): ChatThread[] {
    return [thread, ...threads.filter((t) => t.id !== thread.id)]
  }

  /** Forget thread `id`: out of the list, and closed if it was open. */
  function dropThread(id: string) {
    set((s) => ({
      chatThreads: s.chatThreads.filter((t) => t.id !== id),
      ...(s.activeChatThreadId === id ? CLOSED : {}),
    }))
  }

  /**
   * Show `view` as the open thread. A picture picked to continue from stays picked only
   * while its message is in the branch on screen, so Send never branches from a picture
   * the user can't see; the viewer closes the same way.
   */
  function showView(view: ChatThreadView) {
    set((s) => {
      const listed = (picture: ChatPictureRef | null) =>
        picture !== null &&
        view.messages.some((m) => m.message.id === picture.messageId)
      return {
        chatThreadView: view,
        chatContinueFrom: listed(s.chatContinueFrom)
          ? s.chatContinueFrom
          : null,
        chatViewing: listed(s.chatViewing) ? s.chatViewing : null,
      }
    })
  }

  /** Read the open thread `id` again; the answer lands only while it is still open. */
  async function readView(id: string, failTitle: string): Promise<void> {
    const seq = ++viewSeq
    try {
      const view = await getChatThread(id)
      if (seq !== viewSeq || get().activeChatThreadId !== id) return
      showView(view)
    } catch (e) {
      if (seq !== viewSeq || get().activeChatThreadId !== id) return
      set(CLOSED)
      notifyHostError(e, failTitle)
    }
  }

  /**
   * A turn started (a Send in the open thread, a Retry or an Edit): show its messages
   * before its first event lands, while its thread is still open.
   */
  async function showStarted(started: ChatTurnStarted): Promise<void> {
    if (get().activeChatThreadId !== started.threadId) return
    await readView(started.threadId, "Couldn't refresh the chat")
  }

  return {
    chatThreads: [],
    chatThreadsLoaded: false,
    activeChatThreadId: null,
    chatThreadView: null,
    chatJobs: {},
    chatThinking: null,
    chatContinueFrom: null,
    chatComposerFill: null,
    chatViewing: null,

    continueChatFrom: (picture) => set({ chatContinueFrom: picture }),

    editChatPicture: (picture) =>
      set((s) => ({
        chatContinueFrom: picture,
        chatComposerFill: {
          text: EDIT_PICTURE_TEXT,
          seq: (s.chatComposerFill?.seq ?? 0) + 1,
        },
      })),

    viewChatPicture: (picture) => set({ chatViewing: picture }),

    deleteChatPicture: async (galleryItemId) => {
      try {
        await deleteGalleryItems([galleryItemId])
      } catch (e) {
        notifyHostError(e, "Couldn't delete the picture")
      }
    },

    loadChatThinking: async () => {
      const seq = ++thinkingSeq
      try {
        const on = await getChatThinking()
        if (seq === thinkingSeq) set({ chatThinking: on })
      } catch (e) {
        if (seq === thinkingSeq) notifyHostError(e, "Couldn't read Thinking")
      }
    },

    changeChatThinking: async (on) => {
      const seq = ++thinkingSeq
      const was = get().chatThinking
      set({ chatThinking: on })
      try {
        await setChatThinking(on)
      } catch (e) {
        if (seq === thinkingSeq) set({ chatThinking: was })
        notifyHostError(e, "Couldn't change Thinking")
      }
    },

    submitChatMessage: async (draft) => {
      const threadId = get().activeChatThreadId
      // The picture picked with Continue from here, unless the draft names its own.
      const continueFrom = draft.continueFrom ?? get().chatContinueFrom
      let started: ChatTurnStarted
      try {
        started = await sendChatMessage({
          threadId,
          ...draft,
          ...(continueFrom ? { continueFrom } : {}),
        })
      } catch (e) {
        notifyHostError(e, "Couldn't send the message")
        return false
      }
      // Sent: the next message follows the new branch, unless another picture was picked
      // meanwhile.
      if (continueFrom && get().chatContinueFrom === continueFrom) {
        set({ chatContinueFrom: null })
      }
      if (threadId === null) {
        // A new thread: open it, and list it once the list has loaded.
        if (get().activeChatThreadId === null) {
          await get().openChatThread(started.threadId)
        }
        if (get().chatThreadsLoaded) await get().loadChatThreads()
      } else {
        // The message and its (empty) reply, before the first event lands.
        await showStarted(started)
      }
      return true
    },

    stopChat: async () => {
      const id = get().activeChatThreadId
      if (!id) return
      try {
        await stopChatTurn(id)
      } catch (e) {
        notifyHostError(e, "Couldn't stop the chat")
      }
    },

    loadChatThreads: async () => {
      const seq = ++listSeq
      try {
        const threads = await listChatThreads()
        if (seq !== listSeq) return
        set({ chatThreads: threads, chatThreadsLoaded: true })
      } catch (e) {
        if (seq !== listSeq) return
        notifyHostError(e, "Couldn't load your chats", { id: THREADS_TOAST_ID })
      }
    },

    openChatThread: async (id) => {
      if (id === null) {
        // Drop any read still in flight.
        viewSeq++
        set(CLOSED)
        return
      }
      const s = get()
      if (s.activeChatThreadId !== id) {
        set({
          activeChatThreadId: id,
          chatThreadView: null,
          chatContinueFrom: null,
          chatViewing: null,
        })
      }
      await readView(id, "Couldn't open the chat")
    },

    startChatThread: async () => {
      const s = get()
      // The Image tab's active Blueprint, whichever tab asks.
      const blueprintId = computeActiveSelectedId(
        computeTabBlueprints(s.blueprints, "image"),
        s.selectedId
      )
      let thread: ChatThread
      try {
        thread = await createChatThread(blueprintId)
      } catch (e) {
        notifyHostError(e, "Couldn't start a new chat")
        return null
      }
      set((prev) => ({ chatThreads: withThread(prev.chatThreads, thread) }))
      await get().openChatThread(thread.id)
      return thread
    },

    removeChatThread: async (id) => {
      try {
        await deleteChatThread(id)
      } catch (e) {
        notifyHostError(e, "Couldn't delete the chat")
        return
      }
      if (get().activeChatThreadId === id) viewSeq++
      dropThread(id)
    },

    showChatBranch: async (messageId) => {
      const id = get().activeChatThreadId
      if (!id) return
      const seq = ++viewSeq
      try {
        const view = await switchChatBranch(id, messageId)
        if (seq !== viewSeq || get().activeChatThreadId !== id) return
        showView(view)
      } catch (e) {
        if (seq !== viewSeq) return
        notifyHostError(e, "Couldn't show that version")
      }
    },

    retryChatReply: async (messageId) => {
      let started: ChatTurnStarted
      try {
        started = await retryChatMessage(messageId)
      } catch (e) {
        notifyHostError(e, "Couldn't retry the reply")
        return false
      }
      await showStarted(started)
      return true
    },

    reviseChatMessage: async (messageId, text) => {
      let started: ChatTurnStarted
      try {
        started = await editChatMessage(messageId, text)
      } catch (e) {
        notifyHostError(e, "Couldn't edit the message")
        return false
      }
      await showStarted(started)
      return true
    },

    removeChatBranch: async (messageId) => {
      // The version to fall back on: the one before it, else the one after. The host
      // moves the head up to the deleted message's parent, which would hide the other
      // versions and everything under them.
      const shown = get().chatThreadView?.messages.find(
        (m) => m.message.id === messageId
      )
      const fallback = shown
        ? (shown.siblingIds[shown.siblingIndex - 1] ??
          shown.siblingIds[shown.siblingIndex + 1])
        : undefined
      const seq = ++viewSeq
      let view: ChatThreadView
      try {
        view = await deleteChatBranch(messageId)
      } catch (e) {
        notifyHostError(e, "Couldn't delete that version")
        return
      }
      if (get().activeChatThreadId !== view.thread.id) return
      if (fallback !== undefined) {
        // showChatBranch shows its own failure, and drops reads started before it.
        await get().showChatBranch(fallback)
        return
      }
      if (seq !== viewSeq) return
      showView(view)
    },

    handleChatThreadUpdated: ({ threadId, deleted }) => {
      if (deleted) {
        if (get().activeChatThreadId === threadId) viewSeq++
        dropThread(threadId)
        return
      }
      // Its title or place in the list may have changed. Not loaded yet (Chat never
      // opened, or its flag is off): the list loads in full when Chat opens.
      if (get().chatThreadsLoaded) {
        get()
          .loadChatThreads()
          // loadChatThreads shows its own failure.
          .catch(() => {})
      }
      if (get().activeChatThreadId === threadId) {
        // readView shows its own failure.
        readView(threadId, "Couldn't refresh the chat").catch(() => {})
      }
    },

    handleChatMessageUpdated: ({ threadId, message }) => {
      if (get().activeChatThreadId !== threadId) return
      set((s) => {
        const view = s.chatThreadView
        if (!view?.messages.some((m) => m.message.id === message.id)) return {}
        return {
          chatThreadView: {
            ...view,
            messages: view.messages.map((m) =>
              m.message.id === message.id ? { ...m, message } : m
            ),
          },
        }
      })
      // readView shows its own failure.
      readView(threadId, "Couldn't refresh the chat").catch(() => {})
    },

    handleChatGalleryDeleted: (galleryItemId) => {
      const { activeChatThreadId: id, chatThreadView: view } = get()
      if (id === null || view?.thread.id !== id) return
      const listed = view.messages.some((m) =>
        m.assets.some((a) => a.galleryItem?.id === galleryItemId)
      )
      // readView shows its own failure.
      if (listed) readView(id, "Couldn't refresh the chat").catch(() => {})
    },

    handleChatJobProgress: (p) => {
      set((s) => {
        const was = s.chatJobs[p.jobId]
        const live: ChatJobLive = {
          jobId: p.jobId,
          kind: p.kind,
          chat: p.chat ?? was?.chat ?? null,
          status: was?.status ?? "running",
          stage: p.stage,
          message: p.message,
          step: p.stage === "step" ? (p.step ?? null) : (was?.step ?? null),
          max: p.stage === "step" ? (p.max ?? null) : (was?.max ?? null),
          previewPath:
            p.stage === "preview"
              ? (p.previewPath ?? null)
              : (was?.previewPath ?? null),
          previewRev: (was?.previewRev ?? 0) + (p.stage === "preview" ? 1 : 0),
        }
        return { chatJobs: { ...s.chatJobs, [p.jobId]: live } }
      })
    },

    handleChatJobUpdate: (job) => {
      set((s) => {
        if (isTerminalJobStatus(job.status)) {
          if (!(job.id in s.chatJobs)) return {}
          const rest = { ...s.chatJobs }
          delete rest[job.id]
          return { chatJobs: rest }
        }
        const was = s.chatJobs[job.id]
        const live: ChatJobLive = {
          jobId: job.id,
          kind: job.kind,
          chat: job.chat ?? was?.chat ?? null,
          status: job.status,
          stage: was?.stage ?? null,
          message: was?.message ?? "",
          step: was?.step ?? null,
          max: was?.max ?? null,
          previewPath: was?.previewPath ?? null,
          previewRev: was?.previewRev ?? 0,
        }
        return { chatJobs: { ...s.chatJobs, [job.id]: live } }
      })
    },
  }
}
