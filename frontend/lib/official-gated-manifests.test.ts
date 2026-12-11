import { readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it, vi } from "vitest"
import { collectGatedRepos } from "@/lib/catalog-install/gated-repos"
import { planCatalogInstall } from "@/lib/catalog-install/plan"
import type { AcceptanceGate, HfAccess } from "@/lib/host"

/** Packs whose license must be accepted on Hugging Face (so they stay off first-run). */
const KNOWN_GATED_IDS = [
  "flux-dev",
  "flux2-dev",
  "krea2-raw",
  "krea2-turbo",
  "ideogram4",
  "ideogram4-6",
  "flux3-image-klein",
] as const

type ManifestModel = {
  role?: string
  gated?: boolean
  url?: string
  acceptance?: {
    hfPage?: string
    checkRepo?: string
    checkRevision?: string
    checkFile?: string
  }
}

function readManifest(id: string): { models?: ManifestModel[] } {
  const root = join(process.cwd(), "content/blueprints")
  return JSON.parse(readFileSync(join(root, id, "manifest.json"), "utf8")) as {
    models?: ManifestModel[]
  }
}

/** A manifest model's license gate as the Blueprint detail sends it (`LicenseAcceptance::gate`). */
function gateOf(model: ManifestModel): AcceptanceGate | null {
  const a = model.acceptance
  if (!a?.checkRepo) return null
  return {
    repo: a.checkRepo,
    pageUrl: a.hfPage ?? "",
    checkUrl: `https://huggingface.co/${a.checkRepo}/resolve/${a.checkRevision}/${a.checkFile}`,
  }
}

describe("official gated manifests", () => {
  it("sets model.acceptance so list_blueprints marks requiresHfToken without probing", () => {
    for (const id of KNOWN_GATED_IDS) {
      expect(
        (readManifest(id).models ?? []).some((m) => m.acceptance?.checkRepo),
        `${id} should name a license to accept on at least one model`
      ).toBe(true)
    }
  })

  it("gates Flux.1 Dev on the Black Forest Labs repo it downloads from", () => {
    const repo = "black-forest-labs/FLUX.1-dev"
    const unet = (readManifest("flux-dev").models ?? []).find(
      (m) => m.role === "unet"
    )
    const gate = unet ? gateOf(unet) : null
    expect(gate).toMatchObject({
      repo,
      pageUrl: `https://huggingface.co/${repo}`,
    })
    // Same repo and commit as the download, so the check is the download's own gate.
    const checkUrl = gate?.checkUrl ?? ""
    const checkDir = checkUrl.slice(0, checkUrl.lastIndexOf("/") + 1)
    expect(unet?.url?.startsWith(checkDir), unet?.url).toBe(true)
  })

  it("gates Ideogram 4.6 on Ideogram's ComfyUI repo it downloads from", () => {
    // That repo has a gate of its own: accepting on the model card's repo alone would
    // pass a check made there and still have the download refused.
    const repo = "ideogram-ai/Ideogram-4.6-dev-Comfy"
    const unet = (readManifest("ideogram4-6").models ?? []).find(
      (m) => m.role === "unet"
    )
    const gate = unet ? gateOf(unet) : null
    expect(gate).toMatchObject({
      repo,
      pageUrl: `https://huggingface.co/${repo}`,
    })
    // Checked at the very commit the file downloads from.
    const commit = `https://huggingface.co/${repo}/resolve/${unet?.acceptance?.checkRevision}/`
    expect(gate?.checkUrl.startsWith(commit), gate?.checkUrl).toBe(true)
    expect(unet?.url?.startsWith(commit), unet?.url).toBe(true)
  })
})

describe("installing Flux.1 Dev", () => {
  const models = (readManifest("flux-dev").models ?? []).map((m) => ({
    gated: Boolean(m.acceptance),
    url: m.url,
    acceptance: gateOf(m),
  }))
  const bfl = {
    id: "black-forest-labs/FLUX.1-dev",
    pageUrl: "https://huggingface.co/black-forest-labs/FLUX.1-dev",
    fileUrl: models.find((m) => m.acceptance)?.acceptance?.checkUrl,
  }
  const plan = (
    huggingface: boolean,
    check: (repos: { fileUrl: string }[]) => Promise<HfAccess[]>
  ) =>
    planCatalogInstall({
      row: { kind: "blueprint", id: "flux-dev" },
      tokens: { huggingface, civitai: false },
      // `list_blueprints` sets this for any model with `acceptance`.
      blueprint: { requiresHfToken: models.some((m) => m.acceptance) },
      collectGatedRepos: (id) =>
        collectGatedRepos(id, async () => ({ models })),
      checkGatedAccess: check,
    })

  it("asks for a Hugging Face token first", async () => {
    const check = vi.fn(async (): Promise<HfAccess[]> => ["granted"])
    expect(await plan(false, check)).toEqual({
      action: "gate",
      need: { type: "hf-token" },
    })
    expect(check).not.toHaveBeenCalled()
  })

  it("then sends the user to accept on Black Forest Labs' page until they have", async () => {
    const check = vi.fn(async (): Promise<HfAccess[]> => ["termsNotAccepted"])
    expect(await plan(true, check)).toEqual({
      action: "gate",
      need: { type: "gated-terms", repos: [bfl] },
    })
    expect(check).toHaveBeenCalledWith([bfl])
    expect(
      await plan(true, async (): Promise<HfAccess[]> => ["granted"])
    ).toEqual({ action: "proceed" })
  })
})
