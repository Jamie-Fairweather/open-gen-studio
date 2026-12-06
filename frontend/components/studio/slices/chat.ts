import type { StateCreator } from "zustand"
import type { JobProgress, JobUpdated } from "@/lib/host"
import type { StudioStore } from "../studio-store-types"

/**
 * Chat mode's part of the studio store. For now it only receives the job events of Jobs
 * Chat queued (`host-listeners-chat.ts`), which the Image screens never see. It ignores
 * them until the chat screens are built.
 */
export type ChatSlice = {
  /** A `jobs://progress` event of a Job Chat queued (`isChatJob`). */
  handleChatJobProgress: (p: JobProgress) => void
  /** A `jobs://updated` event of a Job Chat queued (`isChatJob`). */
  handleChatJobUpdate: (job: JobUpdated) => void
}

/** Zustand slice: Chat mode. */
export const createChatSlice: StateCreator<
  StudioStore,
  [],
  [],
  ChatSlice
> = () => ({
  handleChatJobProgress: () => {},
  handleChatJobUpdate: () => {},
})
