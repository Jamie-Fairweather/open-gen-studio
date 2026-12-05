import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import {
  cancelJob,
  discardTempToolImage,
  isTauri,
  listPromptToolsModels,
  runImageToPrompt,
  runPromptEnhance,
  type Job,
  type JobProgress,
  type PromptToolsModels,
  type PromptToolsResult,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notify, notifyError, notifyInfo, notifySuccess } from "@/lib/notify"
import {
  addImagePaths,
  enhanceModePayload,
  IMAGE_TO_PROMPT_MAX_IMAGES,
  imageToPromptFields,
  type ImageSetModeId,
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
 * How far a running tool's model has written: `step` tokens so far (reasoning included),
 * of at most `max`. The model usually stops well before `max`.
 */
export type ToolProgress = { step: number; max: number }

/**
 * Draft + job state for Image-to-Prompt. `result` is always what Copy and Use in
 * Studio send; `fields` is an editing view over it, set only when Structured / JSON
 * output split cleanly into sections (edits rewrite `result`).
 */
export type ImageToPromptToolState = {
  /**
   * The images to read, in the order they were added (up to `IMAGE_TO_PROMPT_MAX_IMAGES`).
   * Previews are made from these paths when shown, never stored.
   */
  imagePaths: string[]
  /** What to write when there are several images; a single image ignores it. */
  imageMode: ImageSetModeId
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
  /** "Think first": the model reasons before it answers (slower). Off by default. */
  thinking: boolean
  /** Tokens written so far while the model runs; null before it starts and once it ends. */
  progress: ToolProgress | null
  /**
   * The model's reasoning for `result` when Think first was on. Memory only: never saved
   * with the session, never copied or sent to the studio.
   */
  reasoning: string | null
}

/** Draft + job state for Prompt Enhance. */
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
  /** "Think first": the model reasons before it answers (slower). Off by default. */
  thinking: boolean
  /** Tokens written so far while the model runs; null before it starts and once it ends. */
  progress: ToolProgress | null
  /**
   * The model's reasoning for `result` when Think first was on. Memory only: never saved
   * with the session, never copied or sent to the studio.
   */
  reasoning: string | null
}

/** Image-to-Prompt and Prompt Enhance job state for the studio store. */
export type ToolsSlice = {
  imageToPrompt: ImageToPromptToolState
  promptEnhance: PromptEnhanceToolState
  /**
   * The last `list_prompt_tools_models` answer, or null before the first one. Kept so the
   * model gate shows a tool at once on later visits instead of "Checking model…" each time.
   */
  promptToolsModels: PromptToolsModels | null
  /** Keep the latest model check (memory only: never saved with the session). */
  setPromptToolsModels: (models: PromptToolsModels) => void
  /**
   * Check the Prompt Tools models again, after one was installed or uninstalled. A failed
   * check keeps the last answer; the model gate checks again whenever a tool opens.
   */
  refreshPromptToolsModels: () => Promise<void>
  patchImageToPrompt: (patch: Partial<ImageToPromptToolState>) => void
  patchPromptEnhance: (patch: Partial<PromptEnhanceToolState>) => void
  setImageToPrompt: Dispatch<SetStateAction<ImageToPromptToolState>>
  setPromptEnhance: Dispatch<SetStateAction<PromptEnhanceToolState>>
  /**
   * Make `path` Image-to-Prompt's only source (null clears them all) and let go of the
   * uploads it replaces; a gallery hand-off starts fresh this way. Refused while a run is
   * active, since the run reads the images it started with: returns false, and `path` (an
   * upload that came in meanwhile) is let go instead.
   */
  setImageToPromptImage: (path: string | null) => boolean
  /**
   * Add `paths` to Image-to-Prompt's images, in order, skipping ones it already has. Past
   * `IMAGE_TO_PROMPT_MAX_IMAGES` the rest are left out (uploads let go) and the panel says
   * so. Refused while a run is active, like `setImageToPromptImage`. Returns how many were
   * added.
   */
  addImageToPromptImages: (paths: string[]) => number
  /**
   * Take `path` out of Image-to-Prompt's images and let go of its upload. Refused (false)
   * while a run is active.
   */
  removeImageToPromptImage: (path: string) => boolean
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
export type ToolKey = "imageToPrompt" | "promptEnhance"

const TOOL_KEYS: readonly ToolKey[] = ["imageToPrompt", "promptEnhance"]

/** The fields both tools share for running a job. */
type ToolJobState = Pick<
  ImageToPromptToolState,
  | "busy"
  | "cancelling"
  | "status"
  | "error"
  | "jobId"
  | "result"
  | "negative"
  | "progress"
  | "reasoning"
>

const TOOL_COPY: Record<ToolKey, { failed: string; ready: string }> = {
  imageToPrompt: { failed: "Prompt tool failed", ready: "Prompt ready" },
  promptEnhance: { failed: "Enhance failed", ready: "Enhanced prompt ready" },
}

const WAITING = "Waiting in queue…"
/** What the host says while a run with "Think first" on is running (`prompt_tools::run`). */
const THINKING = "Thinking before answering…"
const CANCELLING = "Cancelling…"

/** What a finished job leaves on its tool: idle, no job. */
const IDLE = {
  busy: false,
  cancelling: false,
  jobId: null,
  status: null,
  progress: null,
} as const

const initialImageToPrompt = (): ImageToPromptToolState => ({
  imagePaths: [],
  imageMode: "common",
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
  thinking: false,
  progress: null,
  reasoning: null,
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
  thinking: false,
  progress: null,
  reasoning: null,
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
function savedResult(job: Job): PromptToolsResult | null {
  try {
    const params: unknown = JSON.parse(job.paramsJson)
    const result =
      typeof params === "object" && params !== null && "result" in params
        ? (params as { result: unknown }).result
        : null
    return typeof result === "object" &&
      result !== null &&
      typeof (result as PromptToolsResult).prompt === "string"
      ? (result as PromptToolsResult)
      : null
  } catch {
    return null
  }
}

/** What the panel says when images past the cap were left out. */
function tooManyImages(): string {
  return `Image to Prompt takes up to ${IMAGE_TO_PROMPT_MAX_IMAGES} images. The rest were left out.`
}

/**
 * Let go of an image Image-to-Prompt no longer shows: the host deletes it when it is an
 * upload no queued job reads (a gallery image or any other file is never touched).
 */
function discardImage(path: string) {
  void discardTempToolImage(path).catch(() => {})
}

/** Zustand slice: Image-to-Prompt and Prompt Enhance jobs, plus their progress routing. */
export const createToolsSlice: StateCreator<StudioStore, [], [], ToolsSlice> = (
  set,
  get
) => {
  const patchTool = (key: ToolKey, patch: Partial<ToolJobState>) => {
    set((s) => ({ [key]: { ...s[key], ...patch } }) as Partial<StudioStore>)
  }

  /** End `key`'s run with `prompt`; `reasoning` is the model's, shown beside it. */
  const finishWithPrompt = (
    key: ToolKey,
    prompt: string,
    negative: string | null,
    reasoning: string | null
  ) => {
    if (key === "imageToPrompt") {
      const cur = get().imageToPrompt
      set({
        imageToPrompt: {
          ...cur,
          ...IDLE,
          result: prompt,
          fields: imageToPromptFields(
            prompt,
            cur.format,
            cur.imagePaths.length,
            cur.imageMode
          ),
          negative,
          reasoning,
          error: null,
        },
      })
    } else {
      patchTool(key, {
        ...IDLE,
        result: prompt,
        negative,
        reasoning,
        error: null,
      })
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
      finishWithPrompt(
        key,
        prompt,
        p.result?.negative ?? null,
        p.reasoning?.trim() || null
      )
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
    if (get()[key].cancelling) return
    // Tokens written move the bar; any other step (freeing VRAM) takes it away.
    const progress =
      p.stage === "step" && p.step != null && p.max != null && p.max > 0
        ? { step: p.step, max: p.max }
        : null
    patchTool(key, p.message ? { status: p.message, progress } : { progress })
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
    // cancelToolJob shows its own failure.
    if (cur.jobId === id && cur.cancelling)
      cancelToolJob(key, id).catch(() => {})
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

  /**
   * Start a run of `key`'s tool. Nothing happens while one runs; `missing` (what the user
   * still has to give) or running outside the desktop app is shown on the panel instead.
   * `queue` asks the host for the job.
   */
  const runTool = async (
    key: ToolKey,
    missing: string | null,
    queue: () => Promise<Job>
  ) => {
    if (get()[key].busy) return
    const error =
      missing ?? (isTauri() ? null : "Prompt Tools require the desktop app.")
    if (error) {
      patchTool(key, { error })
      return
    }
    patchTool(key, {
      busy: true,
      cancelling: false,
      jobId: null,
      error: null,
      status: "Queued…",
      progress: null,
      reasoning: null,
    })
    try {
      claimToolJob(key, (await queue()).id)
    } catch (e) {
      failRun(key, e)
    }
  }

  /** A saved draft change to `key`'s panel (merged, or a React-style updater). */
  const updateTool = <K extends ToolKey>(
    key: K,
    next: SetStateAction<StudioStore[K]>
  ) => {
    set((s) => ({ [key]: applySet(s[key], next) }) as Partial<StudioStore>)
    schedulePersistToolsSession()
  }

  return {
    imageToPrompt: initialImageToPrompt(),
    promptEnhance: initialPromptEnhance(),
    promptToolsModels: null,

    setPromptToolsModels: (models) => set({ promptToolsModels: models }),

    refreshPromptToolsModels: async () => {
      if (!isTauri()) return
      try {
        set({ promptToolsModels: await listPromptToolsModels() })
      } catch {
        // Keep the last answer: the gate's own check reports a failure when a tool opens.
      }
    },

    patchImageToPrompt: (patch) =>
      updateTool("imageToPrompt", (cur) => ({ ...cur, ...patch })),
    patchPromptEnhance: (patch) =>
      updateTool("promptEnhance", (cur) => ({ ...cur, ...patch })),
    setImageToPrompt: (next) => updateTool("imageToPrompt", next),
    setPromptEnhance: (next) => updateTool("promptEnhance", next),

    setImageToPromptImage: (path) => {
      const cur = get().imageToPrompt
      if (cur.busy) {
        if (path && !cur.imagePaths.includes(path)) discardImage(path)
        return false
      }
      get().patchImageToPrompt({ imagePaths: path ? [path] : [], error: null })
      for (const old of cur.imagePaths) if (old !== path) discardImage(old)
      return true
    },

    addImageToPromptImages: (incoming) => {
      const cur = get().imageToPrompt
      if (cur.busy) {
        for (const path of incoming)
          if (!cur.imagePaths.includes(path)) discardImage(path)
        return 0
      }
      const { paths, added, overflow } = addImagePaths(cur.imagePaths, incoming)
      for (const path of overflow) discardImage(path)
      get().patchImageToPrompt({
        imagePaths: paths,
        error: overflow.length > 0 ? tooManyImages() : null,
      })
      return added.length
    },

    removeImageToPromptImage: (path) => {
      const cur = get().imageToPrompt
      if (cur.busy) return false
      if (!cur.imagePaths.includes(path)) return true
      get().patchImageToPrompt({
        imagePaths: cur.imagePaths.filter((p) => p !== path),
        error: null,
      })
      discardImage(path)
      return true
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
      // Think first is a choice about how to run, not part of the draft: it stays.
      set({
        promptEnhance: {
          ...initialPromptEnhance(),
          input,
          thinking: cur.thinking,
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
        const job = jobs.find((j) => j.id === id && j.kind === "prompt-tools")
        if (!job) {
          patchTool(key, IDLE)
          flushPersistToolsSession()
          continue
        }
        if (job.status === "queued" || job.status === "running") {
          const running = get()[key].thinking ? THINKING : "Running…"
          patchTool(key, {
            busy: true,
            status: job.status === "queued" ? WAITING : running,
          })
          continue
        }
        if (job.status === "paused") {
          patchTool(key, { busy: true, status: "Paused" })
          continue
        }
        if (job.status === "completed") {
          const result = savedResult(job)
          // The reasoning is never saved with the job, so a restart has none to show.
          if (result)
            finishWithPrompt(key, result.prompt, result.negative, null)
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

    runImageToPromptTool: () => {
      const cur = get().imageToPrompt
      const { imagePaths } = cur
      return runTool(
        "imageToPrompt",
        imagePaths.length > 0 ? null : "Choose an image first.",
        () =>
          runImageToPrompt({
            imagePaths,
            format: cur.format,
            target: cur.target,
            arch: selectPromptToolsArch(get()),
            model: get().promptToolsModels?.active ?? null,
            thinking: cur.thinking,
            mode: cur.imageMode,
          })
      )
    },

    runPromptEnhanceTool: () => {
      const cur = get().promptEnhance
      const prompt = cur.input.trim()
      return runTool(
        "promptEnhance",
        prompt ? null : "Enter a prompt to enhance.",
        () =>
          runPromptEnhance({
            prompt,
            target: cur.target,
            arch: selectPromptToolsArch(get()),
            mode: enhanceModePayload(cur.mode, cur.styleLook),
            model: get().promptToolsModels?.active ?? null,
            thinking: cur.thinking,
          })
      )
    },

    cancelImageToPromptTool: () => cancelTool("imageToPrompt"),
    cancelPromptEnhanceTool: () => cancelTool("promptEnhance"),
  }
}

/** A progress event for `job` to replay its saved ending through the live handler. */
function progressOf(job: Job): JobProgress {
  return { jobId: job.id, kind: job.kind, stage: "done", message: "" }
}
