import { describe, expect, it, vi } from "vitest"
import type { AcceptanceGate, DownloadSpec, HfAccess } from "@/lib/host"
import { CLOSED_INSTALL_GATE, catalogGatePatch } from "./apply-gate"
import {
  parseAcceptedRepos,
  withAcceptedRepos,
  withoutAcceptedRepos,
} from "./gated-acks"
import {
  collectGatedRepos,
  gatedReposFromAcceptance,
  gatedReposFromUrls,
} from "./gated-repos"
import { planCatalogInstall, tokenStatusFrom } from "./plan"
import {
  addPendingUpscaleId,
  blueprintIdOf,
  downloadJobFor,
  dropPendingUpscaleId,
  installingBlueprintId,
  installingLoraKey,
  installingUpscaleId,
  isPromptToolsJob,
  liveUpscaleIds,
  liveControlModelIds,
  controlModelIdOf,
  loraKeyOf,
  nextPendingUpscaleIds,
  queuedBlueprintIds,
  queuedLoraKeys,
  queuedUpscaleIds,
  upscaleIdOf,
} from "./snapshot"
import { startCatalogInstall } from "./start"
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

    // CivitAI's name somewhere in the URL is not a CivitAI host.
    for (const loraUrl of [
      "https://civitai.com.evil.example/x",
      "https://evil.example/?x=civitai.com",
    ]) {
      expect(
        await planCatalogInstall({
          row: { kind: "lora", id: "l1", arch: "flux" },
          tokens,
          loraUrl,
        }),
        loraUrl
      ).toEqual({ action: "proceed" })
    }
  })

  it("gates a ControlNet or style model with a license to accept like a gated Blueprint", async () => {
    const gate: AcceptanceGate = {
      repo: flux.id,
      pageUrl: flux.pageUrl,
      checkUrl: flux.fileUrl,
    }
    const controlNet = (
      t: typeof tokens,
      access: HfAccess[],
      acceptance: AcceptanceGate[] = [gate]
    ) =>
      planCatalogInstall({
        row: { kind: "control-model", id: "style-flux-redux" },
        tokens: t,
        controlModel: { acceptance },
        collectGatedRepos: async () => gatedReposFromAcceptance(acceptance),
        checkGatedAccess: async () => access,
      })

    // A HF token first, then the terms Hugging Face hasn't seen accepted.
    expect(await controlNet(tokens, ["granted"])).toEqual({
      action: "gate",
      need: { type: "hf-token" },
    })
    expect(await controlNet(both, ["termsNotAccepted"])).toEqual({
      action: "gate",
      need: { type: "gated-terms", repos: [flux] },
    })
    expect(await controlNet(both, ["tokenRejected"])).toEqual({
      action: "gate",
      need: { type: "hf-token", rejected: true },
    })
    expect(await controlNet(both, ["granted"])).toEqual({ action: "proceed" })
    // No gated file (or no catalog facts at all): nothing to ask, even without a token.
    expect(await controlNet(tokens, ["unknown"], [])).toEqual({
      action: "proceed",
    })
    expect(
      await planCatalogInstall({
        row: { kind: "control-model", id: "sd15-canny" },
        tokens,
      })
    ).toEqual({ action: "proceed" })
  })

  it("proceeds for upscaler, Prompt Tools, and Runtime", async () => {
    for (const row of [
      { kind: "upscale", id: "u1" },
      { kind: "prompt-tools", provider: "qwenvl" },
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
    await startCatalogInstall({ kind: "prompt-tools", provider: "qwenvl" }, h)

    const runtime = await startCatalogInstall(
      { kind: "runtime", engine: "comfyui" },
      h
    )
    expect(h.installRuntime).toHaveBeenCalled()
    expect(runtime.status).toBe("runtime")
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

describe("license acceptance gates", () => {
  const mirrorUrl =
    "https://huggingface.co/Comfy-Org/Krea-2/resolve/abc/krea2_turbo.safetensors"
  const krea = {
    repo: "krea/Krea-2-Turbo",
    pageUrl: "https://huggingface.co/krea/Krea-2-Turbo",
    checkUrl:
      "https://huggingface.co/krea/Krea-2-Turbo/resolve/def/model_index.json",
  }
  const kreaRepo = {
    id: krea.repo,
    pageUrl: krea.pageUrl,
    fileUrl: krea.checkUrl,
  }
  const kreaBlueprint = async () => ({
    models: [
      { gated: true, url: mirrorUrl, acceptance: krea },
      {
        gated: false,
        url: "https://huggingface.co/Comfy-Org/Krea-2/resolve/abc/te.safetensors",
      },
      {
        gated: true,
        url: "https://huggingface.co/org/other/resolve/abc/x.safetensors",
      },
    ],
  })

  it("names the maker's repo, page and check file, never the mirror", async () => {
    expect(await collectGatedRepos("krea2-turbo", kreaBlueprint)).toEqual([
      kreaRepo,
      {
        id: "org/other",
        pageUrl: "https://huggingface.co/org/other",
        fileUrl: "https://huggingface.co/org/other/resolve/abc/x.safetensors",
      },
    ])
  })

  const plan = (
    tokens: { huggingface: boolean; civitai: boolean },
    check: (repos: { fileUrl: string }[]) => Promise<HfAccess[]>
  ) =>
    planCatalogInstall({
      row: { kind: "blueprint", id: "krea2-turbo" },
      tokens,
      blueprint: { requiresHfToken: true },
      collectGatedRepos: async (id) =>
        (await collectGatedRepos(id, kreaBlueprint)).slice(0, 1),
      checkGatedAccess: check,
    })

  it("asks for a HF token first, even though the mirror itself is open", async () => {
    const check = vi.fn(async (): Promise<HfAccess[]> => ["granted"])
    expect(await plan(tokens, check)).toEqual({
      action: "gate",
      need: { type: "hf-token" },
    })
    expect(check).not.toHaveBeenCalled()
  })

  it("checks the maker's file before the mirror download is queued", async () => {
    const both = { huggingface: true, civitai: false }
    const check = vi.fn(async (): Promise<HfAccess[]> => ["termsNotAccepted"])
    expect(await plan(both, check)).toEqual({
      action: "gate",
      need: { type: "gated-terms", repos: [kreaRepo] },
    })
    expect(check).toHaveBeenCalledWith([kreaRepo])
    expect(
      await plan(both, async (): Promise<HfAccess[]> => ["granted"])
    ).toEqual({ action: "proceed" })
    expect(
      await plan(both, async (): Promise<HfAccess[]> => ["tokenRejected"])
    ).toEqual({ action: "gate", need: { type: "hf-token", rejected: true } })
  })
})

describe("gatedReposFromAcceptance", () => {
  it("names each maker repo once, checked with its gate's check file", () => {
    const redux = {
      repo: "black-forest-labs/FLUX.1-Redux-dev",
      pageUrl: "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev",
      checkUrl:
        "https://huggingface.co/black-forest-labs/FLUX.1-Redux-dev/resolve/11de/model_index.json",
    }
    expect(
      gatedReposFromAcceptance([redux, { ...redux, checkUrl: "other" }])
    ).toEqual([
      {
        id: redux.repo,
        pageUrl: redux.pageUrl,
        fileUrl: redux.checkUrl,
      },
    ])
    expect(gatedReposFromAcceptance([])).toEqual([])
  })
})

describe("gatedReposFromUrls", () => {
  it("dedupes repos, keeps the first file of each, and drops links that aren't HF files", () => {
    expect(
      gatedReposFromUrls([
        "https://huggingface.co/org/model/resolve/abc/f.safetensors",
        "https://huggingface.co/org/model/resolve/abc/g.safetensors",
        "https://example.com/x.safetensors",
        "",
        "https://huggingface.co/org/vae/resolve/abc/ae.safetensors",
      ])
    ).toEqual([
      {
        id: "org/model",
        pageUrl: "https://huggingface.co/org/model",
        fileUrl: "https://huggingface.co/org/model/resolve/abc/f.safetensors",
      },
      {
        id: "org/vae",
        pageUrl: "https://huggingface.co/org/vae",
        fileUrl: "https://huggingface.co/org/vae/resolve/abc/ae.safetensors",
      },
    ])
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

/** A download job, as the snapshot helpers see it. */
const job = (spec: DownloadSpec) => ({ spec })

describe("snapshot + uninstall helpers", () => {
  it("reads which Catalog row each job installs from its typed spec", () => {
    const blueprint = job({ kind: "blueprint", id: "bp1" })
    // A LoRA pack id may hold colons; nothing has to split a text key any more.
    const lora = job({ kind: "lora", id: "a:b", arch: "z-image" })
    const upscale = job({ kind: "upscale", id: "usdu" })
    const tools = job({ kind: "prompt-tools", provider: "qwenvl" })
    const runtime = job({ kind: "runtime", engine: "comfyui" })

    expect(blueprintIdOf(blueprint)).toBe("bp1")
    expect(loraKeyOf(lora)).toBe("a:b:z-image")
    expect(upscaleIdOf(upscale)).toBe("usdu")
    expect(isPromptToolsJob(tools)).toBe(true)
    for (const other of [lora, upscale, tools, runtime]) {
      expect(blueprintIdOf(other)).toBeNull()
    }
    expect(loraKeyOf(blueprint)).toBeNull()
    expect(upscaleIdOf(runtime)).toBeNull()
    expect(isPromptToolsJob(runtime)).toBe(false)
  })

  it("finds the job installing one row: running, then waiting, then paused", () => {
    const running = job({ kind: "control-model", id: "c1" })
    const waiting = job({ kind: "blueprint", id: "bp1" })
    const paused = job({ kind: "upscale", id: "u1" })
    const snapshot = {
      active: running,
      queued: [job({ kind: "upscale", id: "other" }), waiting],
      paused: [paused],
    }
    expect(downloadJobFor(snapshot, "control-model", "c1")).toBe(running)
    expect(downloadJobFor(snapshot, "blueprint", "bp1")).toBe(waiting)
    expect(downloadJobFor(snapshot, "upscale", "u1")).toBe(paused)
    // Same id, other kind: not the same row.
    expect(downloadJobFor(snapshot, "blueprint", "c1")).toBeNull()
    expect(
      downloadJobFor({ active: null, queued: [] }, "upscale", "u1")
    ).toBeNull()
  })

  it("derives installing ids and pending upscale", () => {
    const snapshot = {
      active: job({ kind: "blueprint", id: "bp1" }),
      queued: [
        job({ kind: "blueprint", id: "a" }),
        job({ kind: "lora", id: "x", arch: "flux" }),
        job({ kind: "upscale", id: "u1" }),
        job({ kind: "prompt-tools", provider: "qwenvl" }),
        job({ kind: "runtime", engine: "comfyui" }),
      ],
    }
    expect(installingBlueprintId(snapshot)).toBe("bp1")
    expect(installingBlueprintId({ active: null, queued: [] })).toBeNull()
    // Only Blueprint jobs: other kinds' keys no longer pass for Blueprint ids.
    expect(queuedBlueprintIds(snapshot)).toEqual(["a"])
    expect(
      installingLoraKey({
        active: job({ kind: "lora", id: "pack1", arch: "sdxl" }),
        queued: [],
      })
    ).toBe("pack1:sdxl")
    expect(installingLoraKey(snapshot)).toBeNull()
    expect(queuedLoraKeys(snapshot)).toEqual(["x:flux"])
    expect(
      installingUpscaleId({
        active: job({ kind: "upscale", id: "m1" }),
        queued: [],
      })
    ).toBe("m1")
    expect(queuedUpscaleIds(snapshot)).toEqual(["u1"])

    const up = {
      active: job({ kind: "upscale", id: "m1" }),
      queued: [
        job({ kind: "upscale", id: "m2" }),
        job({ kind: "blueprint", id: "other" }),
      ],
    }
    expect([...liveUpscaleIds({ active: null, queued: [] })]).toEqual([])
    // ControlNet and style rows: active, queued and paused all count as busy.
    expect([
      ...liveControlModelIds({
        active: job({ kind: "control-model", id: "c1" }),
        queued: [
          job({ kind: "control-model", id: "c2" }),
          job({ kind: "upscale", id: "m2" }),
        ],
        paused: [job({ kind: "control-model", id: "c3" })],
      }),
    ]).toEqual(["c1", "c2", "c3"])
    expect(controlModelIdOf(job({ kind: "upscale", id: "x" }))).toBeNull()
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
  })
})
