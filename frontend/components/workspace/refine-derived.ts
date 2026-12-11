import type { UpscaleModelInfo } from "@/lib/host"
import { isRecipeArch } from "@/lib/arch"
import { resolveUpscaleModelId, restorerName } from "@/lib/blueprint-helpers"

/** Display-ready refine fields: selected model, scale, output size, and install busy flags. */
export type RefineDerived = {
  selected: UpscaleModelInfo | undefined
  /** Name of the selected restore model (SUPIR, SeedVR2), which takes no Ultimate SD Upscale; null for a plain upscale model. */
  restorer: "SUPIR" | "SeedVR2" | null
  effectiveScale: number
  outW: number | null
  outH: number | null
  turboArch: boolean
  modelInstalling: boolean
  modelQueued: boolean
  modelBusy: boolean
  usduInstalling: boolean
  usduQueued: boolean
  usduBusy: boolean
}

/** Collapse model, USDU, and install flags into display-ready refine fields. A restore model (SUPIR, SeedVR2) caps scale at 2×; turbo arches get a USDU caution. */
export function deriveRefineState(opts: {
  models: UpscaleModelInfo[]
  modelId: string
  usduEnabled: boolean
  usduScale: 2 | 4
  width?: number
  height?: number
  arch?: string | null
  installingId: string | null
  queuedIds: string[]
  pendingIds: string[]
}): RefineDerived {
  // Resolved like the Generate payload, so the menu shows what gets sent.
  const modelId = resolveUpscaleModelId(opts.models, opts.modelId)
  const selected = opts.models.find((m) => m.id === modelId)
  const restorer = restorerName(selected)
  const modelScale = selected?.scale ?? 4
  const effectiveScale = restorer
    ? Math.min(modelScale, 2)
    : opts.usduEnabled
      ? opts.usduScale
      : modelScale
  const outW =
    typeof opts.width === "number" && Number.isFinite(opts.width)
      ? Math.round(opts.width * effectiveScale)
      : null
  const outH =
    typeof opts.height === "number" && Number.isFinite(opts.height)
      ? Math.round(opts.height * effectiveScale)
      : null
  const arch = opts.arch
  const turboArch =
    isRecipeArch(arch ?? "") &&
    (arch === "krea2" ||
      arch === "z-image" ||
      arch === "flux" ||
      arch === "flux2" ||
      arch === "flux3" ||
      arch === "ideogram4" ||
      arch === "ideogram4.6")
  const modelInstalling =
    selected != null &&
    (opts.installingId === selected.id ||
      (opts.pendingIds.includes(selected.id) &&
        !opts.queuedIds.includes(selected.id)))
  const modelQueued =
    selected != null &&
    opts.queuedIds.includes(selected.id) &&
    opts.installingId !== selected.id
  const usduInstalling =
    opts.installingId === "usdu" ||
    (opts.pendingIds.includes("usdu") && !opts.queuedIds.includes("usdu"))
  const usduQueued =
    opts.queuedIds.includes("usdu") && opts.installingId !== "usdu"

  return {
    selected,
    restorer,
    effectiveScale,
    outW,
    outH,
    turboArch,
    modelInstalling,
    modelQueued,
    modelBusy: modelInstalling || modelQueued,
    usduInstalling,
    usduQueued,
    usduBusy: usduInstalling || usduQueued,
  }
}

/** What Refine and Upscale show under a restore model, in place of the Ultimate SD Upscale controls. */
export function restoreNote(restorer: "SUPIR" | "SeedVR2"): string {
  if (restorer === "SeedVR2") {
    return "SeedVR2 restores soft or damaged detail as it upscales. It needs an NVIDIA RTX 20-series or newer card; on AMD, Intel or an older card, pick a plain upscale model. It downloads about 3.5 GB (3B) or 8.3 GB (7B), plus a 0.5 GB VAE."
  }
  return "SUPIR downloads about 2.5 GB, plus the RealVisXL SDXL model it builds on (about 7 GB, shared with the RealVisXL Blueprint), and needs a GPU with roughly 12 GB of VRAM or more. It refines as it upscales and is still experimental in ComfyUI. Its license doesn't allow commercial use."
}
