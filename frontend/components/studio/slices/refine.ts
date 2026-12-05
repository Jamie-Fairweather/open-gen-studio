import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import {
  addPendingUpscaleId,
  catalogGatePatch,
  dropPendingUpscaleId,
  notifyUninstallSummary,
  planCatalogInstall,
  startCatalogInstall,
  tokenStatusFrom,
} from "@/lib/catalog-install"
import {
  ensureDownload,
  installComfyui,
  providerTokenStatus,
  uninstallCatalogRow,
  uninstallLoraVariant,
  type LoraStackEntry,
  type PromptToolsModelId,
} from "@/lib/host"
import { isRecipeArch, type RecipeArch } from "@/lib/arch"
import type { MissingModels } from "@/lib/generate-lane"
import { notifyHostError } from "@/lib/host-error"
import type { StudioStore } from "../studio-store-types"
import { applySet, DEFAULT_UPSCALE_MODEL_ID } from "./helpers"
import {
  flushPersistImageSession,
  schedulePersistImageSession,
} from "./session-persist"

const catalogHost = {
  ensureDownload,
  installRuntime: installComfyui,
}

/** Whether an install is waiting on a token or gated-terms dialog. */
function tokenDialogOpen(s: StudioStore): boolean {
  return (
    s.hfTokenDialogOpen || s.civitaiTokenDialogOpen || s.gatedModelDialogOpen
  )
}

/** LoRA stack, Refine/USDU, and catalog-install starts for the studio store. */
export type RefineSlice = {
  loraStack: LoraStackEntry[]
  upscaleEnabled: boolean
  upscaleModelId: string
  usduEnabled: boolean
  usduScale: 2 | 4
  usduSteps: number
  usduDenoise: number
  /** Optimistic: ids clicked for install before Downloads snapshot catches up. */
  pendingUpscaleIds: string[]
  setLoraStack: Dispatch<SetStateAction<LoraStackEntry[]>>
  setUpscaleEnabled: Dispatch<SetStateAction<boolean>>
  setUpscaleModelId: Dispatch<SetStateAction<string>>
  setUsduEnabled: Dispatch<SetStateAction<boolean>>
  setUsduScale: Dispatch<SetStateAction<2 | 4>>
  setUsduSteps: Dispatch<SetStateAction<number>>
  setUsduDenoise: Dispatch<SetStateAction<number>>
  beginLoraInstall: (id: string, arch: RecipeArch) => Promise<void>
  beginLoraUninstall: (id: string, arch: RecipeArch) => Promise<void>
  beginUpscaleInstall: (id: string) => Promise<void>
  /**
   * Uninstall upscale model `id` (with the file a SUPIR or SeedVR2 model shares, once nothing
   * else needs it) and say what happened. The lists reload on `upscale://updated`.
   */
  beginUpscaleUninstall: (id: string) => Promise<void>
  /**
   * Start installing the LoRAs and upscale model Generate found missing. Stops
   * at a token dialog, which resumes that LoRA once the token is saved.
   */
  beginMissingModelsInstall: (missing: MissingModels) => Promise<void>
  beginUsduInstall: () => Promise<void>
  /**
   * Uninstall Ultimate SD Upscale (refused while a queued job refines with it) and say
   * what happened. Its card reloads on `upscale://updated`.
   */
  beginUsduUninstall: () => Promise<void>
  /**
   * Queue the download of Prompt Tools model `model` (`qwen3.5-9b`, `qwen3.5-4b`). A
   * failure shows a toast and then rejects, so the tool's model gate can keep the reason
   * next to its Install button.
   */
  beginPromptToolsInstall: (model: string) => Promise<void>
  /**
   * Uninstall Prompt Tools model `model` (both tools share it), say what happened, then
   * check the models again so the tools use the other one or show Install.
   */
  beginPromptToolsUninstall: (model: PromptToolsModelId) => Promise<void>
}

/** Zustand slice: LoRA stack, Refine/USDU, and catalog install starts. */
export const createRefineSlice: StateCreator<
  StudioStore,
  [],
  [],
  RefineSlice
> = (set, get) => ({
  loraStack: [],
  upscaleEnabled: false,
  upscaleModelId: DEFAULT_UPSCALE_MODEL_ID,
  usduEnabled: false,
  usduScale: 2,
  usduSteps: 8,
  usduDenoise: 0.15,
  pendingUpscaleIds: [],

  // LoRA strength and the USDU steps/denoise sliders call their setters on
  // every tick, so those writes are debounced; toggles and pickers flush.
  setLoraStack: (next) => {
    set((s) => ({ loraStack: applySet(s.loraStack, next) }))
    schedulePersistImageSession()
  },
  setUpscaleEnabled: (next) => {
    set((s) => ({ upscaleEnabled: applySet(s.upscaleEnabled, next) }))
    flushPersistImageSession()
  },
  setUpscaleModelId: (next) => {
    set((s) => ({ upscaleModelId: applySet(s.upscaleModelId, next) }))
    flushPersistImageSession()
  },
  setUsduEnabled: (next) => {
    set((s) => ({ usduEnabled: applySet(s.usduEnabled, next) }))
    flushPersistImageSession()
  },
  setUsduScale: (next) => {
    set((s) => ({ usduScale: applySet(s.usduScale, next) }))
    flushPersistImageSession()
  },
  setUsduSteps: (next) => {
    set((s) => ({ usduSteps: applySet(s.usduSteps, next) }))
    schedulePersistImageSession()
  },
  setUsduDenoise: (next) => {
    set((s) => ({ usduDenoise: applySet(s.usduDenoise, next) }))
    schedulePersistImageSession()
  },

  beginLoraInstall: async (id, arch) => {
    try {
      const pack = get().loraPacks.find((p) => p.id === id)
      const variant = pack?.variants.find((v) => v.arch === arch)
      const status = await providerTokenStatus()
      set({
        hasCivitaiToken: status.civitai,
        civitaiTokenEnvVar: status.civitaiEnvVar,
      })
      const plan = await planCatalogInstall({
        row: { kind: "lora", id, arch },
        tokens: tokenStatusFrom(status),
        loraUrl: variant?.url ?? "",
      })
      if (plan.action === "gate") {
        set(catalogGatePatch(plan.need, { kind: "lora", id, arch }))
        return
      }
      await startCatalogInstall({ kind: "lora", id, arch }, catalogHost)
    } catch (e) {
      notifyHostError(e, "LoRA install failed")
    }
  },

  beginLoraUninstall: async (id, arch) => {
    try {
      const summary = await uninstallLoraVariant(id, arch)
      // Its file is gone: leaving it on the stack would send a job that fails.
      // A file still on disk (shared with another installed LoRA, not a
      // download the app recorded, or locked) means this one still works.
      const fileLeft =
        summary.kept > 0 || summary.skipped > 0 || summary.failed.length > 0
      if (!fileLeft) {
        get().setLoraStack((prev) => prev.filter((entry) => entry.id !== id))
      }
      const name = get().loraPacks.find((p) => p.id === id)?.name ?? id
      notifyUninstallSummary(name, summary)
    } catch (e) {
      notifyHostError(e, "LoRA uninstall failed")
    }
  },

  beginUpscaleInstall: async (id) => {
    set((s) => ({
      pendingUpscaleIds: addPendingUpscaleId(s.pendingUpscaleIds, id),
    }))
    try {
      const result = await startCatalogInstall(
        { kind: "upscale", id },
        catalogHost
      )
      // Already installed / no job → drop optimistic pending (snapshot won't clear it).
      if (result.status === "ready" || !result.jobId) {
        set((s) => ({
          pendingUpscaleIds: dropPendingUpscaleId(s.pendingUpscaleIds, id),
        }))
      }
    } catch (e) {
      set((s) => ({
        pendingUpscaleIds: dropPendingUpscaleId(s.pendingUpscaleIds, id),
      }))
      notifyHostError(e, "Upscale install failed")
    }
  },

  beginUpscaleUninstall: async (id) => {
    const name = get().upscaleModels.find((m) => m.id === id)?.name ?? id
    try {
      const summary = await uninstallCatalogRow({ kind: "upscale", id })
      notifyUninstallSummary(name, summary)
    } catch (e) {
      notifyHostError(e, `Couldn't uninstall ${name}`)
    }
  },

  beginMissingModelsInstall: async (missing) => {
    if (missing.upscaler) await get().beginUpscaleInstall(missing.upscaler.id)
    for (const lora of missing.loras) {
      if (!isRecipeArch(lora.arch)) continue
      await get().beginLoraInstall(lora.id, lora.arch)
      // One pending LoRA per token dialog: the next one would replace it.
      if (tokenDialogOpen(get())) return
    }
  },

  beginUsduInstall: async () => {
    await get().beginUpscaleInstall("usdu")
  },

  beginUsduUninstall: async () => {
    const name = "Ultimate SD Upscale"
    try {
      const summary = await uninstallCatalogRow({ kind: "upscale", id: "usdu" })
      notifyUninstallSummary(name, summary)
    } catch (e) {
      notifyHostError(e, `Couldn't uninstall ${name}`)
    }
  },

  beginPromptToolsInstall: async (model) => {
    try {
      await startCatalogInstall(
        { kind: "prompt-tools", provider: model },
        catalogHost
      )
    } catch (e) {
      notifyHostError(e, "Prompt Tools install failed")
      throw e
    }
  },

  beginPromptToolsUninstall: async (model) => {
    try {
      const summary = await uninstallCatalogRow({
        kind: "prompt-tools",
        provider: model,
      })
      notifyUninstallSummary("Prompt Tools", summary)
    } catch (e) {
      notifyHostError(e, "Couldn't uninstall Prompt Tools")
    }
    // Also after a refusal or a partial removal: show what is installed now.
    await get().refreshPromptToolsModels()
  },
})
