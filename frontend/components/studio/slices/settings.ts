import type { Dispatch, SetStateAction } from "react"
import type { StateCreator } from "zustand"
import {
  catalogGatePatch,
  CLOSED_INSTALL_GATE,
  collectGatedRepos,
  gatedReposFromAcceptance,
  notifyUninstallSummary,
  parseAcceptedRepos,
  planCatalogInstall,
  SETTING_HF_TERMS_ACCEPTED,
  startCatalogInstall,
  tokenStatusFrom,
  withAcceptedRepos,
  withoutAcceptedRepos,
  type HfGatedInstall,
  type PendingInstall,
  type PlanCatalogInstallInput,
} from "@/lib/catalog-install"
import {
  checkHfAccess,
  clearProviderToken,
  ensureDownload,
  getBlueprint,
  installComfyui,
  listControlModels,
  listSettings,
  providerTokenStatus,
  setProviderToken,
  setSetting,
  uninstallBlueprint,
  type ProviderTokenStatus,
  type TokenSaveCheck,
} from "@/lib/host"
import type { GatedModelRepo } from "@/lib/hf"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifySuccess, notifyWarning } from "@/lib/notify"
import type { StudioStore } from "../studio-store-types"
import { applySet } from "./helpers"

const catalogHost = {
  ensureDownload,
  installRuntime: installComfyui,
}

/**
 * Toast for a saved token. `unverified` means the provider couldn't be asked, so a wrong
 * token would still only show up when a download starts.
 */
function notifyTokenSaved(title: string, check: TokenSaveCheck, then: string) {
  if (check === "verified") {
    notifySuccess(title, then)
    return
  }
  notifyWarning(
    title,
    `It couldn't be checked right now (offline?), so it was saved unchecked. ${then}`
  )
}

/**
 * Outcome of `requestBlueprintInstall`. It never throws: a failure comes back as
 * `ok: false` so callers (the first-run wizard) can show it and offer Retry.
 */
export type BlueprintInstallRequest =
  | {
      ok: true
      /** Download status: "queued"/"running"/"paused", or "ready" when already on disk. */
      status: string
      /** The download job, or null when nothing needed downloading. */
      jobId: string | null
    }
  | { ok: false; error: string }

/** Provider tokens, gated-terms dialogs, and blueprint install/uninstall for the studio store. */
export type SettingsSlice = {
  /** True when a token is stored in the OS credential store. */
  hasHfToken: boolean
  /** Draft for settings input — never loaded from the backend. */
  hfToken: string
  hfTokenDirty: boolean
  hfTokenSaving: boolean
  hfTokenDialogOpen: boolean
  gatedModelDialogOpen: boolean
  gatedModelRepos: GatedModelRepo[]
  /**
   * Gated repo ids the user said they accepted, kept across restarts. Only trusted when
   * Hugging Face can't be asked. `null` until first read from settings.
   */
  acceptedGatedRepos: readonly string[] | null
  /**
   * `HF_TOKEN` / `HUGGING_FACE_HUB_TOKEN` when set. Downloads fall back to it whenever
   * no token is saved, so Clear alone doesn't stop the app using a token.
   */
  hfTokenEnvVar: string | null
  /** Why the saved token couldn't be read from the OS credential store, if it failed. */
  hfTokenReadError: string | null
  hasCivitaiToken: boolean
  /** `CIVITAI_API_KEY` when set; same fallback trap as {@link hfTokenEnvVar}. */
  civitaiTokenEnvVar: string | null
  civitaiTokenReadError: string | null
  civitaiToken: string
  civitaiTokenDirty: boolean
  civitaiTokenSaving: boolean
  civitaiTokenDialogOpen: boolean
  /**
   * The one install waiting behind the open token / gated-terms dialog. Every gate
   * replaces it and every cancel clears it, so a confirm only ever resumes this row.
   */
  pendingInstall: PendingInstall | null
  setHasHfToken: Dispatch<SetStateAction<boolean>>
  setHfToken: Dispatch<SetStateAction<string>>
  setHfTokenDirty: Dispatch<SetStateAction<boolean>>
  setHfTokenDialogOpen: Dispatch<SetStateAction<boolean>>
  setGatedModelDialogOpen: Dispatch<SetStateAction<boolean>>
  setHasCivitaiToken: Dispatch<SetStateAction<boolean>>
  setCivitaiToken: Dispatch<SetStateAction<string>>
  setCivitaiTokenDirty: Dispatch<SetStateAction<boolean>>
  setCivitaiTokenDialogOpen: Dispatch<SetStateAction<boolean>>
  /** Cancel: close every gate dialog and forget the install that was waiting. */
  dismissInstallGate: () => void
  /**
   * After a token is saved or terms are accepted: run every gate again, in order, for the
   * waiting install. It starts when nothing else is missing, or the next dialog opens.
   */
  continuePendingInstall: () => Promise<void>
  refreshProviderTokenStatus: () => Promise<void>
  handleSaveHfToken: () => Promise<void>
  handleClearHfToken: () => Promise<void>
  handleSaveCivitaiToken: () => Promise<void>
  handleClearCivitaiToken: () => Promise<void>
  handleGatedModelDialogConfirm: () => Promise<void>
  handleHfTokenDialogConfirm: (token: string) => Promise<void>
  handleCivitaiTokenDialogConfirm: (token: string) => Promise<void>
  /**
   * Run the token and gated-terms gates for a Blueprint or a ControlNet / style reference
   * model, in order. True when it may be queued; false when a dialog opened (the row then
   * waits as `pendingInstall`, and a confirm resumes it) or the check failed (with a toast).
   * `stillWanted` is asked once the checks are back: false (the user cancelled meanwhile)
   * stops there without queueing or opening a dialog.
   */
  checkInstallGates: (
    row: HfGatedInstall,
    stillWanted?: () => boolean
  ) => Promise<boolean>
  /**
   * For setup: run the same gates for `row`, waiting through every dialog they open.
   * Resolves true once nothing is missing, false when the user cancels or a check fails
   * (with a toast). It never queues the download: setup queues it itself once ComfyUI
   * is installed.
   */
  passInstallGates: (row: HfGatedInstall) => Promise<boolean>
  /**
   * Queue a Blueprint download. A failure shows a toast unless `notify` is false (for
   * callers that show the error themselves), and is always returned.
   */
  requestBlueprintInstall: (
    id: string,
    opts?: { notify?: boolean }
  ) => Promise<BlueprintInstallRequest>
  handleInstallBlueprint: (id: string) => Promise<void>
  handleUninstallBlueprint: (id: string) => Promise<void>
}

/** Zustand slice: provider tokens, gated-terms dialogs, and blueprint install/uninstall. */
export const createSettingsSlice: StateCreator<
  StudioStore,
  [],
  [],
  SettingsSlice
> = (set, get) => {
  async function refreshStatus(): Promise<ProviderTokenStatus> {
    const status = await providerTokenStatus()
    set({
      hasHfToken: status.huggingface,
      hfTokenEnvVar: status.huggingfaceEnvVar,
      hfTokenReadError: status.huggingfaceError,
      hasCivitaiToken: status.civitai,
      civitaiTokenEnvVar: status.civitaiEnvVar,
      civitaiTokenReadError: status.civitaiError,
    })
    return status
  }

  /** The remembered "I've accepted" repos, read from settings the first time. */
  async function loadAcceptedRepos(): Promise<readonly string[]> {
    const loaded = get().acceptedGatedRepos
    if (loaded) return loaded
    let parsed: string[] = []
    try {
      const settings = await listSettings()
      parsed = parseAcceptedRepos(settings[SETTING_HF_TERMS_ACCEPTED])
    } catch (e) {
      // Start from none: the terms dialog asks again, which is safe.
      notifyHostError(e, "Could not read the accepted model terms")
    }
    // A save made while the read was in flight wins.
    const current = get().acceptedGatedRepos
    if (current) return current
    set({ acceptedGatedRepos: parsed })
    return parsed
  }

  /** Keep `next` as the remembered repos (no-op when unchanged). */
  async function saveAcceptedRepos(next: readonly string[]) {
    if (next === get().acceptedGatedRepos) return
    set({ acceptedGatedRepos: next })
    try {
      await setSetting(SETTING_HF_TERMS_ACCEPTED, JSON.stringify(next))
    } catch (e) {
      notifyHostError(e, "Could not remember the accepted model terms")
    }
  }

  /**
   * What the planner needs to know about `row`: a Blueprint's token flags and where its
   * gated repos come from, or a catalog model's gated files (listed again when the Studio
   * hasn't listed the catalog yet, e.g. a Retry from Downloads).
   */
  async function gateFacts(
    row: HfGatedInstall
  ): Promise<
    Pick<
      PlanCatalogInstallInput,
      "blueprint" | "controlModel" | "collectGatedRepos"
    >
  > {
    if (row.kind === "blueprint") {
      return {
        blueprint: get().blueprints.find((b) => b.id === row.id),
        collectGatedRepos: (blueprintId) =>
          collectGatedRepos(blueprintId, getBlueprint),
      }
    }
    const listed = get().controlModelsCatalog ?? (await listControlModels())
    const acceptance = listed.find((m) => m.id === row.id)?.acceptance ?? []
    return {
      controlModel: { acceptance },
      collectGatedRepos: async () => gatedReposFromAcceptance(acceptance),
    }
  }

  /**
   * Setup waiting on `passInstallGates` for `row`: settled once its gates pass (true) or
   * the gate closes another way, or moves on to another row (false). Only one waits at a
   * time, like `pendingInstall`.
   */
  let gateWaiter: {
    row: HfGatedInstall
    settle: (passed: boolean) => void
  } | null = null

  function settleGateWaiter(passed: boolean) {
    const waiter = gateWaiter
    gateWaiter = null
    waiter?.settle(passed)
  }

  /** True when setup is waiting on the gates of `row`. */
  function waitingOn(row: PendingInstall): boolean {
    return gateWaiter?.row.kind === row.kind && gateWaiter.row.id === row.id
  }

  /** See {@link SettingsSlice.checkInstallGates}. */
  async function ensureInstallGates(
    row: HfGatedInstall,
    stillWanted: () => boolean = () => true
  ): Promise<boolean> {
    return (await runInstallGates(row, stillWanted)) === "pass"
  }

  /**
   * The gates for `row`: `pass` when nothing is missing, `gate` when a dialog opened (the
   * row then waits as `pendingInstall`), `stop` when the check failed (with a toast) or
   * `stillWanted` said no.
   */
  async function runInstallGates(
    row: HfGatedInstall,
    stillWanted: () => boolean
  ): Promise<"pass" | "gate" | "stop"> {
    try {
      const status = await refreshStatus()
      const accepted = await loadAcceptedRepos()
      const plan = await planCatalogInstall({
        row,
        tokens: tokenStatusFrom(status),
        acceptedRepos: accepted,
        ...(await gateFacts(row)),
        checkGatedAccess: (repos) =>
          checkHfAccess(repos.map((repo) => repo.fileUrl)),
      })
      // The access check can take a while; a Cancel in the meantime wins.
      if (!stillWanted()) return "stop"
      if (plan.action === "proceed") return "pass"
      const need = plan.need
      if (need.type === "gated-terms") {
        // Hugging Face says these aren't accepted (or can't say, and nobody vouched for
        // them), so an older "I've accepted" for them no longer counts.
        await saveAcceptedRepos(
          withoutAcceptedRepos(
            accepted,
            need.repos.map((repo) => repo.id)
          )
        )
      }
      if (need.type === "hf-token" && need.rejected) {
        notifyError(
          "Hugging Face refused the token the app has (wrong, expired or revoked). Paste a new one to continue.",
          "Hugging Face token"
        )
      }
      // A gate for another row replaces the one setup was waiting on.
      if (!waitingOn(row)) settleGateWaiter(false)
      // A new row object: `continuePendingInstall` tells a gate that opened again from
      // the one it resumed by identity.
      set(catalogGatePatch(need, { ...row }))
      return "gate"
    } catch (e) {
      notifyHostError(
        e,
        row.kind === "blueprint"
          ? "Couldn't check what this Blueprint needs"
          : "Couldn't check what this model needs"
      )
      return "stop"
    }
  }

  return {
    hasHfToken: false,
    hfToken: "",
    hfTokenDirty: false,
    hfTokenSaving: false,
    hfTokenDialogOpen: false,
    gatedModelDialogOpen: false,
    gatedModelRepos: [],
    acceptedGatedRepos: null,
    hfTokenEnvVar: null,
    hfTokenReadError: null,
    hasCivitaiToken: false,
    civitaiTokenEnvVar: null,
    civitaiTokenReadError: null,
    civitaiToken: "",
    civitaiTokenDirty: false,
    civitaiTokenSaving: false,
    civitaiTokenDialogOpen: false,
    pendingInstall: null,

    setHasHfToken: (next) =>
      set((s) => ({ hasHfToken: applySet(s.hasHfToken, next) })),
    setHfToken: (next) => set((s) => ({ hfToken: applySet(s.hfToken, next) })),
    setHfTokenDirty: (next) =>
      set((s) => ({ hfTokenDirty: applySet(s.hfTokenDirty, next) })),
    setHfTokenDialogOpen: (next) =>
      set((s) => ({ hfTokenDialogOpen: applySet(s.hfTokenDialogOpen, next) })),
    setGatedModelDialogOpen: (next) =>
      set((s) => ({
        gatedModelDialogOpen: applySet(s.gatedModelDialogOpen, next),
      })),
    setHasCivitaiToken: (next) =>
      set((s) => ({ hasCivitaiToken: applySet(s.hasCivitaiToken, next) })),
    setCivitaiToken: (next) =>
      set((s) => ({ civitaiToken: applySet(s.civitaiToken, next) })),
    setCivitaiTokenDirty: (next) =>
      set((s) => ({ civitaiTokenDirty: applySet(s.civitaiTokenDirty, next) })),
    setCivitaiTokenDialogOpen: (next) =>
      set((s) => ({
        civitaiTokenDialogOpen: applySet(s.civitaiTokenDialogOpen, next),
      })),

    dismissInstallGate: () => {
      set(CLOSED_INSTALL_GATE)
      settleGateWaiter(false)
    },

    continuePendingInstall: async () => {
      const pending = get().pendingInstall
      if (!pending) {
        set(CLOSED_INSTALL_GATE)
        return
      }
      // Every gate runs again from the top. The row stays put meanwhile, so the open
      // dialog keeps its state; a gate that still blocks swaps in a new row
      // object, and Cancel clears it.
      const stillWaiting = () => get().pendingInstall === pending
      // The gate moved on to another row: setup's wait for its own is over.
      if (!waitingOn(pending)) settleGateWaiter(false)
      if (pending.kind === "lora") {
        await get().beginLoraInstall(pending.id, pending.arch)
      } else if (await ensureInstallGates(pending, stillWaiting)) {
        set(CLOSED_INSTALL_GATE)
        if (waitingOn(pending)) {
          // Setup is waiting on these gates and queues the download itself.
          settleGateWaiter(true)
          return
        }
        if (pending.kind === "blueprint") {
          await get().requestBlueprintInstall(pending.id)
        } else {
          await get().startControlModelInstall(pending.id)
        }
        return
      }
      // Queued or failed (already reported): no dialog left to show.
      if (stillWaiting()) {
        set(CLOSED_INSTALL_GATE)
        settleGateWaiter(false)
      }
    },

    refreshProviderTokenStatus: async () => {
      try {
        await refreshStatus()
      } catch (e) {
        notifyHostError(e, "Couldn't read your saved keys")
      }
    },

    handleSaveHfToken: async () => {
      set({ hfTokenSaving: true })
      try {
        const token = get().hfToken.trim()
        if (!token) {
          notifyError("Enter a token to save, or use Clear.", "Nothing to save")
          return
        }
        const check = await setProviderToken("huggingFace", token)
        set({
          hfToken: "",
          hfTokenDirty: false,
          hasHfToken: true,
          hfTokenReadError: null,
        })
        notifyTokenSaved(
          "Hugging Face token saved",
          check,
          "Stored securely on this device. Gated model downloads will use it."
        )
      } catch (e) {
        notifyHostError(e, "Couldn't save the Hugging Face token")
      } finally {
        set({ hfTokenSaving: false })
      }
    },

    handleClearHfToken: async () => {
      set({ hfTokenSaving: true })
      try {
        await clearProviderToken("huggingFace")
        set({
          hfToken: "",
          hfTokenDirty: false,
          hasHfToken: false,
        })
        notifySuccess("Hugging Face token cleared", "Token removed.")
      } catch (e) {
        notifyHostError(e, "Couldn't clear the Hugging Face token")
      } finally {
        set({ hfTokenSaving: false })
      }
    },

    handleSaveCivitaiToken: async () => {
      set({ civitaiTokenSaving: true })
      try {
        const token = get().civitaiToken.trim()
        if (!token) {
          notifyError(
            "Enter an API key to save, or use Clear.",
            "Nothing to save"
          )
          return
        }
        const check = await setProviderToken("civitAi", token)
        set({
          civitaiToken: "",
          civitaiTokenDirty: false,
          hasCivitaiToken: true,
          civitaiTokenReadError: null,
        })
        notifyTokenSaved(
          "CivitAI API key saved",
          check,
          "Stored securely on this device. CivitAI downloads will use it."
        )
      } catch (e) {
        notifyHostError(e, "Couldn't save the CivitAI API key")
      } finally {
        set({ civitaiTokenSaving: false })
      }
    },

    handleClearCivitaiToken: async () => {
      set({ civitaiTokenSaving: true })
      try {
        await clearProviderToken("civitAi")
        set({
          civitaiToken: "",
          civitaiTokenDirty: false,
          hasCivitaiToken: false,
        })
        notifySuccess("CivitAI API key cleared", "API key removed.")
      } catch (e) {
        notifyHostError(e, "Couldn't clear the CivitAI API key")
      } finally {
        set({ civitaiTokenSaving: false })
      }
    },

    requestBlueprintInstall: async (id, opts) => {
      try {
        const result = await startCatalogInstall(
          { kind: "blueprint", id },
          catalogHost
        )
        return { ok: true, status: result.status, jobId: result.jobId }
      } catch (e) {
        const error = e instanceof Error ? e.message : String(e)
        if (opts?.notify !== false) {
          notifyHostError(e, "Blueprint install failed")
        }
        return { ok: false, error }
      }
    },

    handleInstallBlueprint: async (id) => {
      if (!(await ensureInstallGates({ kind: "blueprint", id }))) return
      await get().requestBlueprintInstall(id)
    },

    checkInstallGates: (row, stillWanted) =>
      ensureInstallGates(row, stillWanted),

    passInstallGates: async (row) => {
      // A newer wait replaces an older one, which then counts as cancelled.
      settleGateWaiter(false)
      let settle: (passed: boolean) => void = () => {}
      const passed = new Promise<boolean>((resolve) => {
        settle = resolve
      })
      const waiter = { row, settle }
      gateWaiter = waiter
      const outcome = await runInstallGates(row, () => gateWaiter === waiter)
      if (outcome !== "gate" && gateWaiter === waiter) {
        settleGateWaiter(outcome === "pass")
      }
      return passed
    },

    handleUninstallBlueprint: async (id) => {
      try {
        const summary = await uninstallBlueprint(id)
        const name = get().blueprints.find((b) => b.id === id)?.name ?? id
        notifyUninstallSummary(name, summary)
      } catch (e) {
        notifyHostError(e, "Blueprint uninstall failed")
      }
    },

    handleGatedModelDialogConfirm: async () => {
      const ids = get().gatedModelRepos.map((repo) => repo.id)
      await saveAcceptedRepos(withAcceptedRepos(await loadAcceptedRepos(), ids))
      await get().continuePendingInstall()
      const after = get()
      // Only a "not accepted" answer from Hugging Face itself can bring the dialog back.
      if (after.gatedModelDialogOpen) {
        const still = after.gatedModelRepos.map((repo) => repo.id).join(", ")
        notifyError(
          `Hugging Face still shows the terms as not accepted for ${still}. Accept them while signed in to the account that owns your token, then try again.`,
          "Model terms not accepted"
        )
      }
    },

    handleHfTokenDialogConfirm: async (token) => {
      // Throws when Hugging Face refuses the token: the dialog stays open and says so.
      const check = await setProviderToken("huggingFace", token)
      set({
        hfToken: "",
        hfTokenDirty: false,
        hasHfToken: true,
        hfTokenReadError: null,
      })
      notifyTokenSaved("Hugging Face token saved", check, "Continuing…")
      await get().continuePendingInstall()
    },

    handleCivitaiTokenDialogConfirm: async (token) => {
      // Throws when CivitAI refuses the key: the dialog stays open and says so.
      const check = await setProviderToken("civitAi", token)
      set({
        civitaiToken: "",
        civitaiTokenDirty: false,
        hasCivitaiToken: true,
        civitaiTokenReadError: null,
      })
      notifyTokenSaved("CivitAI API key saved", check, "Continuing…")
      await get().continuePendingInstall()
    },
  }
}
