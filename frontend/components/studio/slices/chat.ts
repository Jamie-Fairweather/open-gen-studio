import type { StateCreator } from "zustand"
import {
  createChatThread,
  deleteChatThread,
  getChatThread,
  listChatThreads,
  switchChatBranch,
  type ChatJobRef,
  type ChatThread,
  type ChatThreadUpdated,
  type ChatThreadView,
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
  /** A `chat://thread-updated` event: refresh the list and the open thread, or drop it. */
  handleChatThreadUpdated: (update: ChatThreadUpdated) => void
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

  /** Thread `id` with its threads row first in the list, or added at the top. */
  function withThread(threads: ChatThread[], thread: ChatThread): ChatThread[] {
    return [thread, ...threads.filter((t) => t.id !== thread.id)]
  }

  /** Forget thread `id`: out of the list, and closed if it was open. */
  function dropThread(id: string) {
    set((s) => ({
      chatThreads: s.chatThreads.filter((t) => t.id !== id),
      ...(s.activeChatThreadId === id
        ? { activeChatThreadId: null, chatThreadView: null }
        : {}),
    }))
  }

  /** Read the open thread `id` again; the answer lands only while it is still open. */
  async function readView(id: string, failTitle: string): Promise<void> {
    const seq = ++viewSeq
    try {
      const view = await getChatThread(id)
      if (seq !== viewSeq || get().activeChatThreadId !== id) return
      set({ chatThreadView: view })
    } catch (e) {
      if (seq !== viewSeq || get().activeChatThreadId !== id) return
      set({ activeChatThreadId: null, chatThreadView: null })
      notifyHostError(e, failTitle)
    }
  }

  return {
    chatThreads: [],
    chatThreadsLoaded: false,
    activeChatThreadId: null,
    chatThreadView: null,
    chatJobs: {},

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
        set({ activeChatThreadId: null, chatThreadView: null })
        return
      }
      const s = get()
      if (s.activeChatThreadId !== id) {
        set({ activeChatThreadId: id, chatThreadView: null })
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
        set({ chatThreadView: view })
      } catch (e) {
        if (seq !== viewSeq) return
        notifyHostError(e, "Couldn't show that version")
      }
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
        }
        return { chatJobs: { ...s.chatJobs, [job.id]: live } }
      })
    },
  }
}
