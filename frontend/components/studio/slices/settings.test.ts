import { beforeEach, describe, expect, it, vi } from "vitest"
import { withErrorText } from "@/test/mocks/host-error"
import type { BlueprintModelEntry, HfAccess } from "@/lib/host"
import type { HostFns } from "@/test/mocks/host"

const host = vi.hoisted(() => ({
  // Implementation set in beforeEach (needs fixtures, which load after hoisting).
  providerTokenStatus: vi.fn<HostFns["providerTokenStatus"]>(),
  setProviderToken: vi.fn<HostFns["setProviderToken"]>(),
  checkHfAccess: vi.fn<HostFns["checkHfAccess"]>(),
  clearProviderToken: vi.fn(async () => {}),
  listSettings: vi.fn<HostFns["listSettings"]>(),
  setSetting: vi.fn<HostFns["setSetting"]>(),
  ensureDownload: vi.fn<HostFns["ensureDownload"]>(async () => ({
    status: "queued",
    jobId: "d1",
    message: null,
  })),
  uninstallBlueprint: vi.fn(async () => ({
    removed: 2,
    kept: 1,
    skipped: 0,
    failed: [],
  })),
  // Implementation set in beforeEach (needs fixtures, which load after hoisting).
  getBlueprint: vi.fn<HostFns["getBlueprint"]>(),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("./session-persist", () => ({
  flushPersistImageSession: vi.fn(),
  schedulePersistImageSession: vi.fn(),
}))

import { SETTING_HF_TERMS_ACCEPTED } from "@/lib/catalog-install"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifySuccess, notifyWarning } from "@/lib/notify"
import { createTestStudioStore } from "@/test/create-test-store"
import {
  makeBlueprint,
  makeBlueprintDetail,
  makeLoraPack,
  makeProviderTokenStatus,
} from "@/test/fixtures"

const FLUX_FILE =
  "https://huggingface.co/black-forest-labs/FLUX.1-dev/resolve/main/flux1-dev.safetensors"

/** A blueprint model row; only `gated` and `url` matter to these tests. */
function model(gated: boolean, url?: string): BlueprintModelEntry {
  return {
    filename: "f.safetensors",
    path: "diffusion_models",
    ready: false,
    gated,
    url,
  }
}

/** Provider token state the backend reports; `saved` tokens and env vars can be mixed. */
let tokens = makeProviderTokenStatus()
/** What Hugging Face answers for every gated file. */
let access: HfAccess = "granted"

/** A store with a gated HF Blueprint, a HF+CivitAI Blueprint, and a CivitAI LoRA. */
function storeWithCatalog() {
  const store = createTestStudioStore()
  store.setState({
    blueprints: [
      makeBlueprint({ id: "flux", name: "Flux", requiresHfToken: true }),
      makeBlueprint({
        id: "mixed",
        name: "Mixed",
        requiresHfToken: true,
        requiresCivitaiToken: true,
      }),
      makeBlueprint({ id: "open", name: "Open" }),
    ],
    loraPacks: [
      makeLoraPack({
        id: "civ",
        name: "Civ style",
        variants: [
          {
            arch: "flux",
            url: "https://civitai.com/api/download/models/1",
          } as never,
        ],
      }),
    ],
  })
  return store
}

function queued() {
  return host.ensureDownload.mock.calls.map(([spec]) => spec)
}

beforeEach(() => {
  vi.clearAllMocks()
  tokens = makeProviderTokenStatus()
  access = "granted"
  host.providerTokenStatus.mockImplementation(async () => tokens)
  host.setProviderToken.mockImplementation(async (provider) => {
    tokens = {
      ...tokens,
      ...(provider === "huggingFace"
        ? { huggingface: true }
        : { civitai: true }),
    }
    return "verified"
  })
  host.checkHfAccess.mockImplementation(async (urls) => urls.map(() => access))
  host.listSettings.mockResolvedValue({})
  host.setSetting.mockResolvedValue(undefined)
  host.getBlueprint.mockImplementation(async (id: string) =>
    makeBlueprintDetail({
      id,
      models: [model(true, FLUX_FILE), model(false, "https://example.com/x")],
    })
  )
})

describe("token prompts during installs", () => {
  it("a cancelled LoRA key prompt never hijacks a later Blueprint token confirm (STORE-11)", async () => {
    const store = storeWithCatalog()

    await store.getState().beginLoraInstall("civ", "flux")
    expect(store.getState()).toMatchObject({
      civitaiTokenDialogOpen: true,
      pendingInstall: { kind: "lora", id: "civ", arch: "flux" },
    })
    store.getState().dismissInstallGate()
    expect(store.getState()).toMatchObject({
      civitaiTokenDialogOpen: false,
      pendingInstall: null,
    })

    await store.getState().handleInstallBlueprint("flux")
    expect(store.getState()).toMatchObject({
      hfTokenDialogOpen: true,
      pendingInstall: { kind: "blueprint", id: "flux" },
    })
    await store.getState().handleHfTokenDialogConfirm("hf_new")

    expect(queued()).toEqual([{ kind: "blueprint", id: "flux" }])
    expect(store.getState()).toMatchObject({
      hfTokenDialogOpen: false,
      pendingInstall: null,
    })
  })

  it("a new gate replaces the waiting install and closes the old dialog", async () => {
    const store = storeWithCatalog()
    await store.getState().beginLoraInstall("civ", "flux")
    await store.getState().handleInstallBlueprint("flux")

    expect(store.getState()).toMatchObject({
      civitaiTokenDialogOpen: false,
      hfTokenDialogOpen: true,
      pendingInstall: { kind: "blueprint", id: "flux" },
    })
    // Saving a CivitAI key some other way later can't resume the LoRA either.
    await store.getState().handleHfTokenDialogConfirm("hf_new")
    expect(queued()).toEqual([{ kind: "blueprint", id: "flux" }])
  })

  it("confirming any token runs the remaining gates in order (INSTALL-10)", async () => {
    const store = storeWithCatalog()
    access = "termsNotAccepted"

    await store.getState().handleInstallBlueprint("mixed")
    expect(store.getState().hfTokenDialogOpen).toBe(true)

    await store.getState().handleHfTokenDialogConfirm("hf_new")
    expect(store.getState()).toMatchObject({
      hfTokenDialogOpen: false,
      civitaiTokenDialogOpen: true,
      pendingInstall: { kind: "blueprint", id: "mixed" },
    })

    // The CivitAI confirm used to queue straight away, skipping the terms check.
    await store.getState().handleCivitaiTokenDialogConfirm("civ_new")
    expect(store.getState()).toMatchObject({
      civitaiTokenDialogOpen: false,
      gatedModelDialogOpen: true,
      gatedModelRepos: [
        expect.objectContaining({ id: "black-forest-labs/FLUX.1-dev" }),
      ],
      pendingInstall: { kind: "blueprint", id: "mixed" },
    })
    expect(queued()).toEqual([])

    access = "granted"
    await store.getState().handleGatedModelDialogConfirm()
    expect(queued()).toEqual([{ kind: "blueprint", id: "mixed" }])
    expect(store.getState()).toMatchObject({
      gatedModelDialogOpen: false,
      pendingInstall: null,
    })
  })

  it("a CivitAI confirm resumes a waiting LoRA", async () => {
    const store = storeWithCatalog()
    await store.getState().beginLoraInstall("civ", "flux")
    await store.getState().handleCivitaiTokenDialogConfirm("civ_new")
    expect(queued()).toEqual([{ kind: "lora", id: "civ", arch: "flux" }])
    expect(store.getState().civitaiTokenDialogOpen).toBe(false)
  })

  it("a refused token keeps the dialog and the waiting install", async () => {
    const store = storeWithCatalog()
    await store.getState().handleInstallBlueprint("flux")
    host.setProviderToken.mockRejectedValueOnce(
      new Error("Hugging Face did not accept this token.")
    )

    await expect(
      store.getState().handleHfTokenDialogConfirm("typo")
    ).rejects.toThrow("did not accept")
    expect(store.getState()).toMatchObject({
      hfTokenDialogOpen: true,
      hasHfToken: false,
      pendingInstall: { kind: "blueprint", id: "flux" },
    })
    expect(queued()).toEqual([])
  })

  it.each<HfAccess>(["granted", "termsNotAccepted"])(
    "keeps the waiting install while a confirm re-checks, and a Cancel meanwhile wins (%s)",
    async (late) => {
      const store = storeWithCatalog()
      await store.getState().handleInstallBlueprint("flux")
      const waiting = store.getState().pendingInstall

      // Hold the access check open, as a slow network would.
      let answer: (a: HfAccess[]) => void = () => {}
      host.checkHfAccess.mockImplementationOnce(
        () => new Promise((resolve) => (answer = resolve))
      )
      const confirm = store.getState().handleHfTokenDialogConfirm("hf_new")
      await vi.waitFor(() => expect(host.checkHfAccess).toHaveBeenCalled())

      // Same row the whole time, so the open dialog isn't remounted mid-check.
      expect(store.getState().pendingInstall).toBe(waiting)
      expect(store.getState().hfTokenDialogOpen).toBe(true)

      store.getState().dismissInstallGate()
      answer([late])
      await confirm

      expect(queued()).toEqual([])
      expect(store.getState()).toMatchObject({
        hfTokenDialogOpen: false,
        gatedModelDialogOpen: false,
        pendingInstall: null,
      })
    }
  )

  it("a confirm with nothing waiting just closes the dialogs", async () => {
    const store = storeWithCatalog()
    store.setState({ hfTokenDialogOpen: true })
    await store.getState().handleHfTokenDialogConfirm("hf_new")
    expect(store.getState().hfTokenDialogOpen).toBe(false)
    expect(queued()).toEqual([])
  })

  it("counts tokens from the environment", async () => {
    const store = storeWithCatalog()
    tokens = makeProviderTokenStatus({
      huggingfaceEnvVar: "HF_TOKEN",
      civitaiEnvVar: "CIVITAI_API_KEY",
    })
    await store.getState().handleInstallBlueprint("mixed")
    await store.getState().beginLoraInstall("civ", "flux")
    expect(queued()).toEqual([
      { kind: "blueprint", id: "mixed" },
      { kind: "lora", id: "civ", arch: "flux" },
    ])
    expect(store.getState().hfTokenDialogOpen).toBe(false)
    expect(store.getState().civitaiTokenDialogOpen).toBe(false)
  })
})

describe("gated model access (INSTALL-12)", () => {
  beforeEach(() => {
    tokens = makeProviderTokenStatus({ huggingface: true })
  })

  it("queues without asking once Hugging Face has let the account in", async () => {
    const store = storeWithCatalog()
    await store.getState().handleInstallBlueprint("flux")
    expect(host.checkHfAccess).toHaveBeenCalledWith([FLUX_FILE])
    expect(store.getState().gatedModelDialogOpen).toBe(false)
    expect(queued()).toEqual([{ kind: "blueprint", id: "flux" }])
  })

  it("asks for a new token when Hugging Face refuses the one the app has", async () => {
    const store = storeWithCatalog()
    access = "tokenRejected"
    await store.getState().handleInstallBlueprint("flux")
    expect(store.getState().hfTokenDialogOpen).toBe(true)
    expect(notifyError).toHaveBeenCalledWith(
      expect.stringContaining("refused the token"),
      "Hugging Face token"
    )
    expect(queued()).toEqual([])

    access = "granted"
    await store.getState().handleHfTokenDialogConfirm("hf_new")
    expect(queued()).toEqual([{ kind: "blueprint", id: "flux" }])
  })

  it("remembers \"I've accepted\" per repo when Hugging Face can't be asked", async () => {
    const store = storeWithCatalog()
    access = "unknown"

    await store.getState().handleInstallBlueprint("flux")
    expect(store.getState().gatedModelDialogOpen).toBe(true)
    await store.getState().handleGatedModelDialogConfirm()
    expect(host.setSetting).toHaveBeenCalledWith(
      SETTING_HF_TERMS_ACCEPTED,
      JSON.stringify(["black-forest-labs/FLUX.1-dev"])
    )
    expect(queued()).toEqual([{ kind: "blueprint", id: "flux" }])

    // The next install doesn't ask again.
    await store.getState().handleInstallBlueprint("flux")
    expect(store.getState().gatedModelDialogOpen).toBe(false)
    expect(queued()).toHaveLength(2)

    // Nor does a restart, which reads it back from settings.
    const restarted = storeWithCatalog()
    host.listSettings.mockResolvedValue({
      [SETTING_HF_TERMS_ACCEPTED]: JSON.stringify([
        "black-forest-labs/FLUX.1-dev",
      ]),
    })
    await restarted.getState().handleInstallBlueprint("flux")
    expect(restarted.getState().gatedModelDialogOpen).toBe(false)
    expect(queued()).toHaveLength(3)
  })

  it("keeps the terms dialog and says so when Hugging Face still says no", async () => {
    const store = storeWithCatalog()
    store.setState({ acceptedGatedRepos: ["black-forest-labs/FLUX.1-dev"] })
    access = "termsNotAccepted"

    await store.getState().handleInstallBlueprint("flux")
    expect(store.getState().gatedModelDialogOpen).toBe(true)
    // Hugging Face's "no" outranks the old acceptance, which is dropped.
    expect(store.getState().acceptedGatedRepos).toEqual([])

    await store.getState().handleGatedModelDialogConfirm()
    expect(store.getState()).toMatchObject({
      gatedModelDialogOpen: true,
      pendingInstall: { kind: "blueprint", id: "flux" },
      acceptedGatedRepos: [],
    })
    expect(notifyError).toHaveBeenCalledWith(
      expect.stringContaining("black-forest-labs/FLUX.1-dev"),
      "Model terms not accepted"
    )
    expect(queued()).toEqual([])
  })

  it("still asks when saved acceptances can't be read, and reports a failed save", async () => {
    const store = storeWithCatalog()
    access = "unknown"
    host.listSettings.mockRejectedValueOnce(new Error("db locked"))
    await store.getState().handleInstallBlueprint("flux")
    expect(store.getState().gatedModelDialogOpen).toBe(true)
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Could not read the accepted model terms"
    )
    // Nothing changed, so nothing was written over the unreadable setting.
    expect(host.setSetting).not.toHaveBeenCalled()

    host.setSetting.mockRejectedValueOnce(new Error("disk full"))
    await store.getState().handleGatedModelDialogConfirm()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Could not remember the accepted model terms"
    )
    // Remembered for this session anyway.
    expect(queued()).toEqual([{ kind: "blueprint", id: "flux" }])
  })

  it("proceeds when the Blueprint names no gated repo", async () => {
    const store = storeWithCatalog()
    host.getBlueprint.mockRejectedValueOnce(new Error("gone"))
    await store.getState().handleInstallBlueprint("flux")
    expect(host.checkHfAccess).not.toHaveBeenCalled()
    expect(queued()).toEqual([{ kind: "blueprint", id: "flux" }])
  })

  it("reports a failed status read instead of installing", async () => {
    const store = storeWithCatalog()
    host.providerTokenStatus.mockRejectedValueOnce(new Error("tok"))
    await store.getState().handleInstallBlueprint("flux")
    host.providerTokenStatus.mockRejectedValueOnce("plain-tok")
    await store.getState().handleInstallBlueprint("flux")
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("tok"),
      "Couldn't check what this Blueprint needs"
    )
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("plain-tok"),
      "Couldn't check what this Blueprint needs"
    )
    expect(queued()).toEqual([])
  })
})

describe("passInstallGates (setup)", () => {
  const flux = { kind: "blueprint", id: "flux" } as const

  it("waits through the token dialog, then the terms dialog, and never queues", async () => {
    const store = storeWithCatalog()
    access = "termsNotAccepted"
    let result: boolean | null = null
    const passed = store
      .getState()
      .passInstallGates(flux)
      .then((ok) => (result = ok))

    await vi.waitFor(() =>
      expect(store.getState().hfTokenDialogOpen).toBe(true)
    )
    await store.getState().handleHfTokenDialogConfirm("hf_new")
    expect(store.getState()).toMatchObject({
      hfTokenDialogOpen: false,
      gatedModelDialogOpen: true,
      gatedModelRepos: [
        expect.objectContaining({ id: "black-forest-labs/FLUX.1-dev" }),
      ],
    })
    expect(result).toBeNull()

    // "I've accepted" re-checks with Hugging Face, which now lets the account in.
    access = "granted"
    await store.getState().handleGatedModelDialogConfirm()
    await passed
    expect(result).toBe(true)
    expect(store.getState()).toMatchObject({
      gatedModelDialogOpen: false,
      pendingInstall: null,
    })
    // Setup queues the download itself, once ComfyUI is installed.
    expect(queued()).toEqual([])
  })

  it("resolves false when the user cancels a dialog", async () => {
    const store = storeWithCatalog()
    const passed = store.getState().passInstallGates(flux)
    await vi.waitFor(() =>
      expect(store.getState().hfTokenDialogOpen).toBe(true)
    )
    store.getState().dismissInstallGate()
    await expect(passed).resolves.toBe(false)
    expect(queued()).toEqual([])
  })

  it("resolves true at once when the token and terms are already in place", async () => {
    tokens = makeProviderTokenStatus({ huggingface: true })
    const store = storeWithCatalog()
    await expect(store.getState().passInstallGates(flux)).resolves.toBe(true)
    expect(store.getState().hfTokenDialogOpen).toBe(false)
    expect(store.getState().gatedModelDialogOpen).toBe(false)
    expect(queued()).toEqual([])
  })

  it("resolves false when the check fails", async () => {
    const store = storeWithCatalog()
    host.providerTokenStatus.mockRejectedValueOnce(new Error("tok"))
    await expect(store.getState().passInstallGates(flux)).resolves.toBe(false)
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("tok"),
      "Couldn't check what this Blueprint needs"
    )
  })

  it("ends setup's wait when another install's gate replaces it, and queues that one", async () => {
    const store = storeWithCatalog()
    const passed = store.getState().passInstallGates(flux)
    await vi.waitFor(() =>
      expect(store.getState().hfTokenDialogOpen).toBe(true)
    )
    // A gate for another row replaces setup's wait, which then counts as cancelled.
    await store.getState().handleInstallBlueprint("mixed")
    await expect(passed).resolves.toBe(false)
    expect(store.getState().pendingInstall).toMatchObject({ id: "mixed" })
    await store.getState().handleHfTokenDialogConfirm("hf_new")
    await store.getState().handleCivitaiTokenDialogConfirm("civ_new")
    expect(queued()).toEqual([{ kind: "blueprint", id: "mixed" }])
  })
})

describe("Settings token fields", () => {
  it("keeps env-var and credential-store-error status for Settings", async () => {
    const store = createTestStudioStore()
    tokens = makeProviderTokenStatus({
      civitai: true,
      huggingfaceEnvVar: "HF_TOKEN",
      civitaiError: "Access is denied.",
    })
    await store.getState().refreshProviderTokenStatus()
    expect(store.getState()).toMatchObject({
      hasHfToken: false,
      hfTokenEnvVar: "HF_TOKEN",
      hfTokenReadError: null,
      hasCivitaiToken: true,
      civitaiTokenEnvVar: null,
      civitaiTokenReadError: "Access is denied.",
    })

    // A successful save proves the store works again.
    store.setState({ civitaiToken: "key" })
    await store.getState().handleSaveCivitaiToken()
    expect(store.getState().civitaiTokenReadError).toBeNull()
    expect(store.getState().hfTokenEnvVar).toBe("HF_TOKEN")

    host.providerTokenStatus.mockRejectedValueOnce(new Error("st"))
    await store.getState().refreshProviderTokenStatus()
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("st"),
      "Couldn't read your saved keys"
    )
  })

  it("says whether a saved token was checked, and never saves a refused one", async () => {
    const store = createTestStudioStore()

    store.setState({ hfToken: "  " })
    await store.getState().handleSaveHfToken()
    expect(notifyError).toHaveBeenCalledWith(
      "Enter a token to save, or use Clear.",
      "Nothing to save"
    )
    expect(host.setProviderToken).not.toHaveBeenCalled()

    store.setState({ hfToken: "hf_x", hfTokenDirty: true })
    await store.getState().handleSaveHfToken()
    expect(host.setProviderToken).toHaveBeenCalledWith("huggingFace", "hf_x")
    expect(notifySuccess).toHaveBeenCalledWith(
      "Hugging Face token saved",
      expect.any(String)
    )
    expect(store.getState()).toMatchObject({
      hfToken: "",
      hfTokenDirty: false,
      hasHfToken: true,
      hfTokenSaving: false,
    })

    host.setProviderToken.mockResolvedValueOnce("unverified")
    store.setState({ civitaiToken: "civ" })
    await store.getState().handleSaveCivitaiToken()
    expect(notifyWarning).toHaveBeenCalledWith(
      "CivitAI API key saved",
      expect.stringContaining("couldn't be checked")
    )

    host.setProviderToken.mockRejectedValueOnce(
      new Error("Hugging Face did not accept this token.")
    )
    store.setState({ hfToken: "typo", hasHfToken: false })
    await store.getState().handleSaveHfToken()
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("Hugging Face did not accept this token."),
      "Couldn't save the Hugging Face token"
    )
    expect(store.getState()).toMatchObject({
      hfToken: "typo",
      hasHfToken: false,
      hfTokenSaving: false,
    })

    host.setProviderToken.mockRejectedValueOnce("plain-csave")
    store.setState({ civitaiToken: "civ3" })
    await store.getState().handleSaveCivitaiToken()
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("plain-csave"),
      "Couldn't save the CivitAI API key"
    )

    store.setState({ civitaiToken: "" })
    await store.getState().handleSaveCivitaiToken()
    expect(notifyError).toHaveBeenCalledWith(
      "Enter an API key to save, or use Clear.",
      "Nothing to save"
    )
  })

  it("clears tokens and reports failures", async () => {
    const store = createTestStudioStore()
    store.setState({ hasHfToken: true, hasCivitaiToken: true })
    await store.getState().handleClearHfToken()
    await store.getState().handleClearCivitaiToken()
    expect(store.getState()).toMatchObject({
      hasHfToken: false,
      hasCivitaiToken: false,
    })

    host.clearProviderToken.mockRejectedValueOnce(new Error("clr"))
    await store.getState().handleClearHfToken()
    host.clearProviderToken.mockRejectedValueOnce("plain-cclr")
    await store.getState().handleClearCivitaiToken()
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("clr"),
      "Couldn't clear the Hugging Face token"
    )
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("plain-cclr"),
      "Couldn't clear the CivitAI API key"
    )
  })

  it("setters write their fields", () => {
    const store = createTestStudioStore()
    const s = store.getState()
    s.setHasHfToken(true)
    s.setHfToken("t")
    s.setHfTokenDirty(true)
    s.setHfTokenDialogOpen(true)
    s.setGatedModelDialogOpen(true)
    s.setHasCivitaiToken(true)
    s.setCivitaiToken("c")
    s.setCivitaiTokenDirty((prev) => !prev)
    s.setCivitaiTokenDialogOpen(true)
    expect(store.getState()).toMatchObject({
      hasHfToken: true,
      hfToken: "t",
      hfTokenDirty: true,
      hfTokenDialogOpen: true,
      gatedModelDialogOpen: true,
      hasCivitaiToken: true,
      civitaiToken: "c",
      civitaiTokenDirty: true,
      civitaiTokenDialogOpen: true,
    })
  })
})

describe("Blueprint install and uninstall", () => {
  it("requestBlueprintInstall returns the outcome instead of swallowing errors", async () => {
    const store = createTestStudioStore()
    const s = store.getState()

    await expect(s.requestBlueprintInstall("bp1")).resolves.toEqual({
      ok: true,
      status: "queued",
      jobId: "d1",
    })
    expect(host.ensureDownload).toHaveBeenCalledWith({
      kind: "blueprint",
      id: "bp1",
    })

    // Failure: resolves (never rejects) with the message, and toasts by default.
    host.ensureDownload.mockRejectedValueOnce(new Error("disk full"))
    await expect(s.requestBlueprintInstall("bp1")).resolves.toEqual({
      ok: false,
      error: "disk full",
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("disk full"),
      "Blueprint install failed"
    )

    // Callers that show the error themselves (first-run) can skip the toast.
    vi.mocked(notifyError).mockClear()
    host.ensureDownload.mockRejectedValueOnce("plain")
    await expect(
      s.requestBlueprintInstall("bp1", { notify: false })
    ).resolves.toEqual({ ok: false, error: "plain" })
    expect(notifyError).not.toHaveBeenCalled()
  })

  it("installs a Blueprint with no gates straight away", async () => {
    const store = storeWithCatalog()
    await store.getState().handleInstallBlueprint("open")
    expect(host.getBlueprint).not.toHaveBeenCalled()
    expect(queued()).toEqual([{ kind: "blueprint", id: "open" }])
  })

  it("reports what an uninstall removed", async () => {
    const store = createTestStudioStore()
    store.setState({ blueprints: [makeBlueprint({ id: "bp1", name: "Flux" })] })
    await store.getState().handleUninstallBlueprint("bp1")
    expect(host.uninstallBlueprint).toHaveBeenCalledWith("bp1")
    expect(notifySuccess).toHaveBeenCalledWith(
      "Flux",
      "Removed 2 file(s); kept 1 shared"
    )
    host.uninstallBlueprint.mockResolvedValueOnce({
      removed: 3,
      kept: 0,
      skipped: 0,
      failed: [],
    })
    await store.getState().handleUninstallBlueprint("missing")
    expect(notifySuccess).toHaveBeenCalledWith("missing", "Removed 3 file(s)")
    host.uninstallBlueprint.mockRejectedValueOnce(new Error("gone"))
    await store.getState().handleUninstallBlueprint("bp1")
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("gone"),
      "Blueprint uninstall failed"
    )
  })
})
