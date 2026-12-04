import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import {
  cancelJob,
  isTauri,
  runImageToPrompt,
  runPromptEnhance,
  type Job,
  type JobProgress,
  type PromptToolResult,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notify, notifyError, notifyInfo, notifySuccess } from "@/lib/notify"
import {
  enhanceModePayload,
  imageToPromptFields,
  renderStructuredFields,
  type PromptFormatId,
  type PromptTargetId,
  type StructuredFieldLabel,
  type StructuredFields,
  emptyStructuredFields,
} from "@/lib/prompt-tools"
import { selectPromptToolsArch } from "../selectors/select-catalog"
import type { StudioStore } from "../studio-store-types"
import { applySet } from "./helpers"
import {
  flushPersistToolsSession,
  schedulePersistToolsSession,
} from "./session-persist"

/**
 * Draft + job state for Image-to-Prompt. `result` is always what Copy and Use in
 * Studio send; `fields` is an editing view over it, set only when Structured / JSON
 * output split cleanly into sections (edits rewrite `result`).
 */
export type ImageToPromptToolState = {
  imagePath: string | null
  previewUrl: string | null
  format: PromptFormatId
  target: PromptTargetId
  result: string
  negative: string | null
  fields: StructuredFields | null
  busy: boolean
  /** Cancel was pressed and the job has not stopped yet (it may not have an id yet). */
  cancelling: boolean
  status: string | null
  error: string | null
  jobId: string | null
  galleryOpen: boolean
}

/** Draft + job state for Prompt Enhance; `seeded` marks a studio Enhance handoff. */
export type PromptEnhanceToolState = {
  input: string
  result: string
  negative: string | null
  target: PromptTargetId
  mode: string
  styleLook: string
  busy: boolean
  /** Cancel was pressed and the job has not stopped yet (it may not have an id yet). */
  cancelling: boolean
  status: string | null
  error: string | null
  jobId: string | null
  seeded: boolean
}

/** Image-to-Prompt and Prompt Enhance job state for the studio store. */
export type ToolsSlice = {
  imageToPrompt: ImageToPromptToolState
  promptEnhance: PromptEnhanceToolState
  patchImageToPrompt: (patch: Partial<ImageToPromptToolState>) => void
  patchPromptEnhance: (patch: Partial<PromptEnhanceToolState>) => void
  setImageToPrompt: Dispatch<SetStateAction<ImageToPromptToolState>>
  setPromptEnhance: Dispatch<SetStateAction<PromptEnhanceToolState>>
  /** Edit one section and rewrite `result` to match; no-op without section editors. */
  editImageToPromptField: (label: StructuredFieldLabel, value: string) => void
  /**
   * Fresh session from studio Enhance: seeds the input and clears the last result, with an
   * Undo toast when that throws away a draft. A running enhance is left alone (never
   * cancelled or wiped); the user is told instead.
   */
  seedPromptEnhance: (prompt: string) => void
  runImageToPromptTool: () => Promise<void>
  runPromptEnhanceTool: () => Promise<void>
  /** Cancel the running Image-to-Prompt job, even before its run call has returned an id. */
  cancelImageToPromptTool: () => Promise<void>
  /** Cancel the running Prompt Enhance job, even before its run call has returned an id. */
  cancelPromptEnhanceTool: () => Promise<void>
  /**
   * A `jobs://progress` event of a Prompt Tools job. It goes only to the tool whose job it
   * is; one that arrives before that tool knows its job id is kept until it does.
   */
  handleToolJobProgress: (p: JobProgress) => void
  /**
   * After a restart: show each panel's saved job again from the host's job rows — still
   * waiting, paused, or finished with its result or error.
   */
  restoreToolJobs: (jobs: Job[]) => void
}

/** Which Prompt Tool a job belongs to (its slice key). */
type ToolKey = "imageToPrompt" | "promptEnhance"

const TOOL_KEYS: readonly ToolKey[] = ["imageToPrompt", "promptEnhance"]

/** The fields both tools share for running a job. */
type ToolJobState = Pick<
  ImageToPromptToolState,
  "busy" | "cancelling" | "status" | "error" | "jobId" | "result" | "negative"
>

const TOOL_COPY: Record<ToolKey, { failed: string; ready: string }> = {
  imageToPrompt: { failed: "Prompt tool failed", ready: "Prompt ready" },
  promptEnhance: { failed: "Enhance failed", ready: "Enhanced prompt ready" },
}

const WAITING = "Waiting in queue…"
const CANCELLING = "Cancelling…"

/** What a finished job leaves on its tool: idle, no job. */
const IDLE = {
  busy: false,
  cancelling: false,
  jobId: null,
  status: null,
} as const

const initialImageToPrompt = (): ImageToPromptToolState => ({
  imagePath: null,
  previewUrl: null,
  format: "general",
  target: "auto",
  result: "",
  negative: null,
  fields: null,
  busy: false,
  cancelling: false,
  status: null,
  error: null,
  jobId: null,
  galleryOpen: false,
})

const initialPromptEnhance = (): PromptEnhanceToolState => ({
  input: "",
  result: "",
  negative: null,
  target: "auto",
  mode: "expand",
  styleLook: "cinematic",
  busy: false,
  cancelling: false,
  status: null,
  error: null,
  jobId: null,
  seeded: false,
})

export { emptyStructuredFields }

/**
 * Events of Prompt Tools jobs no tool has claimed yet, by job id. The worker can report
 * (or even fail) a job before the run call that queued it returns its id; the tool
 * replays them when it claims the id.
 */
const unclaimedToolEvents = new Map<string, JobProgress[]>()
/** Unclaimed jobs kept at most; older ones are dropped first. */
const MAX_UNCLAIMED_JOBS = 8

function holdUnclaimed(p: JobProgress) {
  const held = unclaimedToolEvents.get(p.jobId) ?? []
  held.push(p)
  unclaimedToolEvents.set(p.jobId, held)
  while (unclaimedToolEvents.size > MAX_UNCLAIMED_JOBS) {
    const oldest = unclaimedToolEvents.keys().next().value
    if (oldest === undefined) break
    unclaimedToolEvents.delete(oldest)
  }
}

/** The result a finished Prompt Tools job saved on its row (`paramsJson.result`). */
function savedResult(job: Job): PromptToolResult | null {
  try {
    const params: unknown = JSON.parse(job.paramsJson)
    const result =
      typeof params === "object" && params !== null && "result" in params
        ? (params as { result: unknown }).result
        : null
    return typeof result === "object" &&
      result !== null &&
      typeof (result as PromptToolResult).prompt === "string"
      ? (result as PromptToolResult)
      : null
  } catch {
    return null
  }
}

/** Zustand slice: Image-to-Prompt and Prompt Enhance jobs, plus their progress routing. */
export const createToolsSlice: StateCreator<StudioStore, [], [], ToolsSlice> = (
  set,
  get
) => {
  const patchTool = (key: ToolKey, patch: Partial<ToolJobState>) => {
    set((s) => ({ [key]: { ...s[key], ...patch } }) as Partial<StudioStore>)
  }

  const finishWithPrompt = (
    key: ToolKey,
    prompt: string,
    negative: string | null
  ) => {
    if (key === "imageToPrompt") {
      const cur = get().imageToPrompt
      set({
        imageToPrompt: {
          ...cur,
          ...IDLE,
          result: prompt,
          fields: imageToPromptFields(prompt, cur.format),
          negative,
          error: null,
        },
      })
    } else {
      patchTool(key, { ...IDLE, result: prompt, negative, error: null })
    }
    flushPersistToolsSession()
    notifySuccess(TOOL_COPY[key].ready)
  }

  /** Apply one event of the job `key` is running. */
  const applyToolEvent = (key: ToolKey, p: JobProgress) => {
    if (p.stage === "done") {
      const prompt = p.result?.prompt ?? p.text ?? ""
      if (!prompt) {
        patchTool(key, { ...IDLE, error: "No prompt returned" })
        flushPersistToolsSession()
        notifyError("No prompt returned")
        return
      }
      finishWithPrompt(key, prompt, p.result?.negative ?? null)
      return
    }
    if (p.stage === "error") {
      // The panel shows the plain-words message; the raw text goes to Copy diagnostics.
      const { message } = notifyHostError(
        p.message ?? "",
        TOOL_COPY[key].failed
      )
      patchTool(key, { ...IDLE, error: message })
      flushPersistToolsSession()
      return
    }
    if (p.stage === "cancelled") {
      patchTool(key, { ...IDLE, error: null })
      flushPersistToolsSession()
      return
    }
    // While Cancel is pending the line keeps saying so, until the job really stops.
    if (p.message && !get()[key].cancelling)
      patchTool(key, { status: p.message })
  }

  const cancelToolJob = async (key: ToolKey, id: string) => {
    try {
      await cancelJob(id)
    } catch (e) {
      notifyHostError(e, "Couldn't cancel")
      // Still running: let Cancel be pressed again.
      if (get()[key].jobId === id) {
        patchTool(key, { cancelling: false, status: null })
      }
    }
  }

  /**
   * The run call returned `id`: this tool owns the job now. Replays the events that came
   * first, and sends a Cancel pressed while the call was out.
   */
  const claimToolJob = (key: ToolKey, id: string) => {
    patchTool(key, {
      jobId: id,
      status: get()[key].cancelling ? CANCELLING : WAITING,
    })
    flushPersistToolsSession()
    const held = unclaimedToolEvents.get(id) ?? []
    unclaimedToolEvents.delete(id)
    for (const p of held) {
      if (get()[key].jobId !== id) break
      applyToolEvent(key, p)
    }
    const cur = get()[key]
    if (cur.jobId === id && cur.cancelling) void cancelToolJob(key, id)
  }

  const cancelTool = async (key: ToolKey) => {
    const cur = get()[key]
    if (!cur.busy || cur.cancelling) return
    patchTool(key, { cancelling: true, status: CANCELLING })
    // No id yet: the run call sends the cancel once it returns one.
    if (cur.jobId) await cancelToolJob(key, cur.jobId)
  }

  const failRun = (key: ToolKey, e: unknown) => {
    const { message } = notifyHostError(e, TOOL_COPY[key].failed)
    patchTool(key, { ...IDLE, error: message })
  }

  return {
    imageToPrompt: initialImageToPrompt(),
    promptEnhance: initialPromptEnhance(),

    patchImageToPrompt: (patch) => {
      set((s) => ({ imageToPrompt: { ...s.imageToPrompt, ...patch } }))
      schedulePersistToolsSession()
    },

    patchPromptEnhance: (patch) => {
      set((s) => ({ promptEnhance: { ...s.promptEnhance, ...patch } }))
      schedulePersistToolsSession()
    },

    setImageToPrompt: (next) => {
      set((s) => ({ imageToPrompt: applySet(s.imageToPrompt, next) }))
      schedulePersistToolsSession()
    },
    setPromptEnhance: (next) => {
      set((s) => ({ promptEnhance: applySet(s.promptEnhance, next) }))
      schedulePersistToolsSession()
    },

    editImageToPromptField: (label, value) => {
      const cur = get().imageToPrompt
      if (!cur.fields) return
      const fields = { ...cur.fields, [label]: value }
      get().patchImageToPrompt({
        fields,
        result: renderStructuredFields(cur.result, fields),
      })
    },

    seedPromptEnhance: (prompt) => {
      const cur = get().promptEnhance
      const input = prompt.trim()
      if (cur.busy) {
        notifyInfo(
          "An enhance is already running",
          "Wait for it to finish, or cancel it, then press Enhance again.",
          "tools-enhance-busy"
        )
        return
      }
      // Target stays "auto": each run sends the active Image Blueprint's arch and the host
      // picks the target from it, so a fresh session follows whichever Blueprint is active.
      set({
        promptEnhance: {
          ...initialPromptEnhance(),
          input,
          seeded: true,
        },
      })
      flushPersistToolsSession()
      const lostDraft =
        (cur.input.trim() !== "" && cur.input.trim() !== input) ||
        cur.result.trim() !== ""
      if (!lostDraft) return
      notify({
        id: "tools-enhance-reseed",
        title: "Prompt Enhancer started fresh",
        description: "Your last draft and result were cleared.",
        type: "info",
        action: {
          label: "Undo",
          onClick: () => {
            // Only while nothing new has started from the fresh session.
            if (get().promptEnhance.busy) return
            set({ promptEnhance: { ...cur, ...IDLE } })
            flushPersistToolsSession()
          },
        },
      })
    },

    handleToolJobProgress: (p) => {
      const owner = TOOL_KEYS.find((key) => get()[key].jobId === p.jobId)
      if (owner) {
        applyToolEvent(owner, p)
        return
      }
      // A tool still waiting for its run call may be about to claim this job.
      if (TOOL_KEYS.some((key) => get()[key].busy && !get()[key].jobId)) {
        holdUnclaimed(p)
      }
    },

    restoreToolJobs: (jobs) => {
      for (const key of TOOL_KEYS) {
        const { jobId: id, busy } = get()[key]
        // A restored panel is idle until now; a busy one started a new run while the job
        // list was loading, and that list may not have its job yet.
        if (!id || busy) continue
        const job = jobs.find((j) => j.id === id && j.kind === "prompt-tool")
        if (!job) {
          patchTool(key, IDLE)
          flushPersistToolsSession()
          continue
        }
        if (job.status === "queued" || job.status === "running") {
          patchTool(key, {
            busy: true,
            status: job.status === "queued" ? WAITING : "Running…",
          })
          continue
        }
        if (job.status === "paused") {
          patchTool(key, { busy: true, status: "Paused" })
          continue
        }
        if (job.status === "completed") {
          const result = savedResult(job)
          if (result) finishWithPrompt(key, result.prompt, result.negative)
          else applyToolEvent(key, { ...progressOf(job), stage: "done" })
          continue
        }
        if (job.status === "failed") {
          applyToolEvent(key, {
            ...progressOf(job),
            stage: "error",
            message: job.error ?? "",
          })
          continue
        }
        applyToolEvent(key, { ...progressOf(job), stage: "cancelled" })
      }
    },

    runImageToPromptTool: async () => {
      const cur = get().imageToPrompt
      if (cur.busy) return
      if (!cur.imagePath) {
        set({ imageToPrompt: { ...cur, error: "Choose an image first." } })
        return
      }
      if (!isTauri()) {
        set({
          imageToPrompt: {
            ...cur,
            error: "Prompt Tools require the desktop app.",
          },
        })
        return
      }

      set({
        imageToPrompt: {
          ...cur,
          busy: true,
          cancelling: false,
          jobId: null,
          error: null,
          status: "Queued…",
        },
      })

      try {
        const job = await runImageToPrompt({
          imagePath: cur.imagePath,
          format: cur.format,
          target: cur.target,
          arch: selectPromptToolsArch(get()),
        })
        claimToolJob("imageToPrompt", job.id)
      } catch (e) {
        failRun("imageToPrompt", e)
      }
    },

    runPromptEnhanceTool: async () => {
      const cur = get().promptEnhance
      if (cur.busy) return
      const prompt = cur.input.trim()
      if (!prompt) {
        set({ promptEnhance: { ...cur, error: "Enter a prompt to enhance." } })
        return
      }
      if (!isTauri()) {
        set({
          promptEnhance: {
            ...cur,
            error: "Prompt Tools require the desktop app.",
          },
        })
        return
      }

      set({
        promptEnhance: {
          ...cur,
          busy: true,
          cancelling: false,
          jobId: null,
          error: null,
          status: "Queued…",
        },
      })

      try {
        const job = await runPromptEnhance({
          prompt,
          target: cur.target,
          arch: selectPromptToolsArch(get()),
          mode: enhanceModePayload(cur.mode, cur.styleLook),
        })
        claimToolJob("promptEnhance", job.id)
      } catch (e) {
        failRun("promptEnhance", e)
      }
    },

    cancelImageToPromptTool: () => cancelTool("imageToPrompt"),
    cancelPromptEnhanceTool: () => cancelTool("promptEnhance"),
  }
}

/** A progress event for `job` to replay its saved ending through the live handler. */
function progressOf(job: Job): JobProgress {
  return { jobId: job.id, kind: job.kind, stage: "done", message: "" }
}
