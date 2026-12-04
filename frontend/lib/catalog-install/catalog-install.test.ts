import { describe, expect, it, vi } from "vitest"
import type { HfAccess } from "@/lib/host"
import { CLOSED_INSTALL_GATE, catalogGatePatch } from "./apply-gate"
import {
  parseAcceptedRepos,
  withAcceptedRepos,
  withoutAcceptedRepos,
} from "./gated-acks"
import { collectGatedRepos } from "./gated-repos"
import {
  isCivitaiUrl,
  blueprintIdFromJobKey,
  isPromptToolsJobKey,
} from "./job-keys"
import { planCatalogInstall, tokenStatusFrom } from "./plan"
import {
  addPendingUpscaleId,
  dropPendingUpscaleId,
  installingBlueprintId,
  installingLoraKey,
  installingPromptToolsProvider,
  installingUpscaleId,
  liveUpscaleIds,
  nextPendingUpscaleIds,
  queuedBlueprintIds,
  queuedLoraKeys,
  queuedUpscaleIds,
} from "./snapshot"
import { downloadSpecFor, startCatalogInstall } from "./start"
import { uninstallToastDescription } from "./uninstall"
import type { CatalogInstallHost, CatalogRow } from "./types"

const tokens = { huggingface: false, civitai: false }

function host(overrides?: Partial<CatalogInstallHost>): CatalogInstallHost {
  return {
    ensureDownload: vi.fn(async () => ({
      status: "queued" as const,
      jobId: "j1",
      message: null,
    })),
    installRuntime: vi.fn(async () => {}),
    ...overrides,
  }
}

describe("tokenStatusFrom", () => {
  it("counts a token from the environment like a saved one", () => {
    const status = {
      huggingface: false,
      civitai: false,
      huggingfaceEnvVar: null,
      civitaiEnvVar: null,
    }
    expect(tokenStatusFrom(status)).toEqual(tokens)
    expect(
      tokenStatusFrom({
        ...status,
        huggingfaceEnvVar: "HF_TOKEN",
        civitaiEnvVar: "CIVITAI_API_KEY",
      })
    ).toEqual({ huggingface: true, civitai: true })
    expect(tokenStatusFrom({ ...status, civitai: true })).toEqual({
      huggingface: false,
      civitai: true,
    })
  })
})

describe("planCatalogInstall", () => {
  const flux = {
    id: "org/model",
    pageUrl: "https://huggingface.co/org/model",
    fileUrl: "https://huggingface.co/org/model/resolve/main/f.safetensors",
  }
  const vae = {
    id: "org/vae",
    pageUrl: "https://huggingface.co/org/vae",
    fileUrl: "https://huggingface.co/org/vae/resolve/main/ae.safetensors",
  }
  const both = { huggingface: true, civitai: true }
  const gatedBlueprint = (access: HfAccess[], acceptedRepos?: string[]) =>
    planCatalogInstall({
      row: { kind: "blueprint", id: "bp1" },
      tokens: both,
      blueprint: { requiresHfToken: true },
      acceptedRepos,
      collectGatedRepos: async () => [flux, vae],
      checkGatedAccess: async () => access,
    })

  it("skips gates when tokens are already decided", async () => {
    const result = await planCatalogInstall({
      row: { kind: "blueprint", id: "bp1" },
      tokens,
      tokensAlreadyDecided: true,
      blueprint: { requiresHfToken: true, requiresCivitaiToken: true },
    })
    expect(result).toEqual({ action: "proceed" })
  })

  it("gates blueprint HF token, then CivitAI key, then terms, in that order", async () => {
    const blueprint = { requiresHfToken: true, requiresCivitaiToken: true }
    const collect = vi.fn(async () => [flux])
    const check = vi.fn(async (): Promise<HfAccess[]> => ["termsNotAccepted"])
    const plan = (t: typeof tokens) =>
      planCatalogInstall({
        row: { kind: "blueprint", id: "bp1" },
        tokens: t,
        blueprint,
        collectGatedRepos: collect,
        checkGatedAccess: check,
      })

    expect(await plan(tokens)).toEqual({
      action: "gate",
      need: { type: "hf-token" },
    })
    // Saving the HF token leaves the CivitAI key and the terms still to check.
    expect(await plan({ huggingface: true, civitai: false })).toEqual({
      action: "gate",
      need: { type: "civitai-token" },
    })
    expect(collect).not.toHaveBeenCalled()
    expect(await plan(both)).toEqual({
      action: "gate",
      need: { type: "gated-terms", repos: [flux] },
    })
    expect(collect).toHaveBeenCalledWith("bp1")
    expect(check).toHaveBeenCalledWith([flux])
  })

  it("asks only about the repos Hugging Face hasn't let in", async () => {
    expect(await gatedBlueprint(["granted", "granted"])).toEqual({
      action: "proceed",
    })
    expect(await gatedBlueprint(["granted", "termsNotAccepted"])).toEqual({
      action: "gate",
      need: { type: "gated-terms", repos: [vae] },
    })
    // A "not accepted" answer wins over an earlier "I've accepted".
    expect(
      await gatedBlueprint(["termsNotAccepted", "granted"], ["org/model"])
    ).toEqual({
      action: "gate",
      need: { type: "gated-terms", repos: [flux] },
    })
  })

  it("trusts a remembered acceptance only when Hugging Face can't answer", async () => {
    expect(await gatedBlueprint(["unknown", "unknown"])).toEqual({
      action: "gate",
      need: { type: "gated-terms", repos: [flux, vae] },
    })
    expect(await gatedBlueprint(["unknown", "unknown"], ["org/model"])).toEqual(
      {
        action: "gate",
        need: { type: "gated-terms", repos: [vae] },
      }
    )
    expect(await gatedBlueprint(["unknown", "granted"], ["org/model"])).toEqual(
      { action: "proceed" }
    )
    // No access check at all reads as "can't answer".
    expect(
      await planCatalogInstall({
        row: { kind: "blueprint", id: "bp1" },
        tokens: both,
        blueprint: { requiresHfToken: true },
        acceptedRepos: ["org/model"],
        collectGatedRepos: async () => [flux],
      })
    ).toEqual({ action: "proceed" })
  })

  it("asks for a new HF token when Hugging Face refuses the one the app has", async () => {
    expect(await gatedBlueprint(["granted", "tokenRejected"])).toEqual({
      action: "gate",
      need: { type: "hf-token", rejected: true },
    })
    expect(await gatedBlueprint(["noToken", "noToken"])).toEqual({
      action: "gate",
      need: { type: "hf-token" },
    })
  })

  it("proceeds when no gated repo can be identified", async () => {
    expect(
      await planCatalogInstall({
        row: { kind: "blueprint", id: "bp1" },
        tokens: both,
        blueprint: { requiresHfToken: true },
      })
    ).toEqual({ action: "proceed" })

    expect(
      await planCatalogInstall({
        row: { kind: "blueprint", id: "plain" },
        tokens,
      })
    ).toEqual({ action: "proceed" })
  })

  it("gates LoRA Civitai URLs only", async () => {
    expect(
      await planCatalogInstall({
        row: { kind: "lora", id: "l1", arch: "flux" },
        tokens,
        loraUrl: "https://civitai.com/x",
      })
    ).toEqual({ action: "gate", need: { type: "civitai-token" } })

    expect(
      await planCatalogInstall({
        row: { kind: "lora", id: "l1", arch: "flux" },
        tokens: { huggingface: false, civitai: true },
        loraUrl: "https://civitai.red/x",
      })
    ).toEqual({ action: "proceed" })

    expect(
      await planCatalogInstall({
        row: { kind: "lora", id: "l1", arch: "flux" },
        tokens,
        loraUrl: "https://hf.co/y",
      })
    ).toEqual({ action: "proceed" })
  })

  it("proceeds for upscaler, Prompt Tools, and Runtime", async () => {
    for (const row of [
      { kind: "upscale", id: "u1" },
      { kind: "promptTools", provider: "qwenvl" },
      { kind: "runtime", engine: "comfyui" },
    ] satisfies CatalogRow[]) {
      expect(await planCatalogInstall({ row, tokens })).toEqual({
        action: "proceed",
      })
    }
  })
})

describe("gated acceptances", () => {
  it("reads the saved setting defensively", () => {
    expect(parseAcceptedRepos(undefined)).toEqual([])
    expect(parseAcceptedRepos("not json")).toEqual([])
    expect(parseAcceptedRepos('{"a":1}')).toEqual([])
    expect(parseAcceptedRepos('["a/b", 3, "a/b", "c/d"]')).toEqual([
      "a/b",
      "c/d",
    ])
  })

  it("adds and removes repo ids, keeping the array when nothing changes", () => {
    const current = ["a/b"]
    expect(withAcceptedRepos(current, ["a/b"])).toBe(current)
    expect(withAcceptedRepos(current, ["c/d", "c/d"])).toEqual(["a/b", "c/d"])
    expect(withoutAcceptedRepos(current, ["x/y"])).toBe(current)
    expect(withoutAcceptedRepos(["a/b", "c/d"], ["a/b"])).toEqual(["c/d"])
  })
})

describe("startCatalogInstall", () => {
  it("maps each Catalog row to Downloads or Runtime", async () => {
    const h = host()
    await startCatalogInstall({ kind: "blueprint", id: "bp1" }, h)
    expect(h.ensureDownload).toHaveBeenCalledWith({
      kind: "blueprint",
      id: "bp1",
    })

    await startCatalogInstall({ kind: "lora", id: "l1", arch: "flux" }, h)
    expect(h.ensureDownload).toHaveBeenCalledWith({
      kind: "lora",
      id: "l1",
      arch: "flux",
    })

    await startCatalogInstall({ kind: "upscale", id: "u1" }, h)
    await startCatalogInstall({ kind: "promptTools", provider: "qwenvl" }, h)

    const runtime = await startCatalogInstall(
      { kind: "runtime", engine: "comfyui" },
      h
    )
    expect(h.installRuntime).toHaveBeenCalled()
    expect(runtime.status).toBe("runtime")

    expect(downloadSpecFor({ kind: "blueprint", id: "x" })).toEqual({
      kind: "blueprint",
      id: "x",
    })
    expect(downloadSpecFor({ kind: "upscale", id: "u1" })).toEqual({
      kind: "upscale",
      id: "u1",
    })
    expect(
      downloadSpecFor({ kind: "promptTools", provider: "qwenvl" })
    ).toEqual({ kind: "promptTools", provider: "qwenvl" })
  })
})

describe("collectGatedRepos", () => {
  it("dedupes HF repos, keeps a file to check access with, and swallows load errors", async () => {
    expect(
      await collectGatedRepos("bp1", async () => ({
        models: [
          {
            gated: true,
            url: "https://huggingface.co/org/model/resolve/main/f.safetensors",
          },
          { gated: false, url: "https://example.com/x" },
          { gated: true, url: "" },
          {
            gated: true,
            url: "https://huggingface.co/org/model/resolve/main/g.safetensors",
          },
        ],
      }))
    ).toEqual([
      {
        id: "org/model",
        pageUrl: "https://huggingface.co/org/model",
        fileUrl: "https://huggingface.co/org/model/resolve/main/f.safetensors",
      },
    ])

    expect(
      await collectGatedRepos("empty", async () => ({ models: null }))
    ).toEqual([])

    expect(
      await collectGatedRepos("boom", async () => {
        throw new Error("gb")
      })
    ).toEqual([])
  })
})

describe("catalogGatePatch", () => {
  it("opens only the matching dialog and replaces the pending row", () => {
    const closed = {
      hfTokenDialogOpen: false,
      civitaiTokenDialogOpen: false,
      gatedModelDialogOpen: false,
      gatedModelRepos: [],
    }
    expect(
      catalogGatePatch({ type: "hf-token" }, { kind: "blueprint", id: "bp1" })
    ).toEqual({
      ...closed,
      pendingInstall: { kind: "blueprint", id: "bp1" },
      hfTokenDialogOpen: true,
    })
    expect(
      catalogGatePatch(
        { type: "civitai-token" },
        { kind: "lora", id: "l1", arch: "flux" }
      )
    ).toEqual({
      ...closed,
      pendingInstall: { kind: "lora", id: "l1", arch: "flux" },
      civitaiTokenDialogOpen: true,
    })
    const repo = {
      id: "a/b",
      pageUrl: "https://huggingface.co/a/b",
      fileUrl: "https://huggingface.co/a/b/resolve/main/x.safetensors",
    }
    expect(
      catalogGatePatch(
        { type: "gated-terms", repos: [repo] },
        { kind: "blueprint", id: "bp2" }
      )
    ).toEqual({
      ...closed,
      pendingInstall: { kind: "blueprint", id: "bp2" },
      gatedModelRepos: [repo],
      gatedModelDialogOpen: true,
    })
    expect(CLOSED_INSTALL_GATE).toEqual({ ...closed, pendingInstall: null })
  })
})

describe("snapshot + uninstall helpers", () => {
  it("derives installing ids and pending upscale", () => {
    const snapshot = {
      active: { jobKey: "blueprint:bp1" },
      queued: [
        { jobKey: "blueprint:a" },
        { jobKey: "lora:x" },
        { jobKey: "upscale:u1" },
        { jobKey: "prompt-tools:qwenvl" },
        { jobKey: "raw" },
      ],
    }
    expect(installingBlueprintId(snapshot)).toBe("bp1")
    expect(installingBlueprintId({ active: null, queued: [] })).toBeNull()
    expect(queuedBlueprintIds(snapshot)).toEqual([
      "a",
      "lora:x",
      "upscale:u1",
      "prompt-tools:qwenvl",
      "raw",
    ])
    expect(
      installingLoraKey({ active: { jobKey: "lora:pack1" }, queued: [] })
    ).toBe("pack1")
    expect(installingLoraKey(snapshot)).toBeNull()
    expect(queuedLoraKeys(snapshot)).toEqual(["x"])
    expect(
      installingUpscaleId({ active: { jobKey: "upscale:m1" }, queued: [] })
    ).toBe("m1")
    expect(queuedUpscaleIds(snapshot)).toEqual(["u1"])
    expect(
      installingPromptToolsProvider({
        active: { jobKey: "prompt-tools:qwenvl" },
        queued: [],
      })
    ).toBe("qwenvl")
    expect(installingPromptToolsProvider(snapshot)).toBeNull()

    const up = {
      active: { jobKey: "upscale:m1" },
      queued: [{ jobKey: "upscale:m2" }, { jobKey: "other:x" }],
    }
    expect([...liveUpscaleIds({ active: {}, queued: [{}] })]).toEqual([])
    expect(queuedLoraKeys({ active: null, queued: [{}] })).toEqual([])
    expect(queuedUpscaleIds({ active: null, queued: [{}] })).toEqual([])
    expect(queuedBlueprintIds({ active: null, queued: [{}] })).toEqual([""])
    expect([...liveUpscaleIds(up)].toSorted()).toEqual(["m1", "m2"])
    expect(nextPendingUpscaleIds(["m1", "m2", "other"], up)).toEqual(["other"])
    expect(addPendingUpscaleId(["u1"], "u1")).toEqual(["u1"])
    expect(addPendingUpscaleId([], "u2")).toEqual(["u2"])
    expect(dropPendingUpscaleId(["u2", "u3"], "u2")).toEqual(["u3"])

    expect(
      uninstallToastDescription({ removed: 2, kept: 1, skipped: 0, failed: [] })
    ).toBe("Removed 2 file(s); kept 1 shared")
    expect(
      uninstallToastDescription({ removed: 3, kept: 0, skipped: 0, failed: [] })
    ).toBe("Removed 3 file(s)")
    expect(isCivitaiUrl("https://Civitai.com/x")).toBe(true)
    expect(blueprintIdFromJobKey("blueprint:z")).toBe("z")
    expect(isPromptToolsJobKey("prompt-tools:x")).toBe(true)
  })
})
