import {
  onCatalogProgress,
  type CatalogProgress,
  type DownloadSpec,
  type LoraPack,
} from "@/lib/host"
import { archLabel } from "@/lib/creator-arches"
import { notifyHostError } from "@/lib/host-error"
import { notifySuccess, RUNTIME_TOAST_ID } from "@/lib/notify"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/** "LoRA ready" toast line: the pack's name and the arch's display name, not raw ids. */
export function loraReadyDescription(
  packs: readonly LoraPack[],
  spec: Extract<DownloadSpec, { kind: "lora" }>
): string {
  const name = packs.find((pack) => pack.id === spec.id)?.name || spec.id
  return `${name} · ${archLabel(spec.arch)}`
}

/** What a failed install's toast is titled, per row kind. */
const FAILED_TITLE: Record<DownloadSpec["kind"], string> = {
  blueprint: "Blueprint install failed",
  lora: "LoRA install failed",
  upscale: "Upscale install failed",
  "control-model": "ControlNet model install failed",
  "custom-node": "Install failed",
  "prompt-tools": "Prompt Tools install failed",
  runtime: "ComfyUI install failed",
}

/**
 * The success toast for a finished install of a row other than the runtime, or `null` when
 * the row shows it itself (Prompt Tools: the tool's panel unlocks).
 */
export function readyToast(
  p: CatalogProgress,
  loraPacks: readonly LoraPack[]
): { title: string; description?: string } | null {
  const spec = p.spec
  switch (spec.kind) {
    case "blueprint":
      // `message` is the Blueprint's name.
      return { title: "Blueprint ready", description: p.message }
    case "lora":
      return {
        title: "LoRA ready",
        description: loraReadyDescription(loraPacks, spec),
      }
    case "upscale":
      // ComfyUI restarts itself to load a new node, so there is nothing to ask of anyone.
      if (spec.id === "usdu") return { title: "Ultimate SD Upscale ready" }
      if (spec.id === "supir") return { title: "SUPIR ready" }
      if (spec.id.startsWith("supir-")) return { title: "SUPIR weights ready" }
      return { title: "Upscale model ready" }
    case "control-model":
      // `message` is the model's name.
      return { title: "Model ready", description: p.message }
    case "custom-node":
      // `message` is the node's name.
      return { title: "Ready", description: p.message }
    case "prompt-tools":
    case "runtime":
      return null
  }
}

/**
 * The ComfyUI card after its install job ended. Every end clears `runtimeBusy`, a cancel
 * too: it used to send nothing, so a cancelled reinstall left the card busy.
 */
function runtimeInstallEnded(p: CatalogProgress, getStore: GetStore) {
  const store = getStore()
  store.setRuntimeBusy(false)
  if (p.stage === "done") {
    store.setRuntimeMessage(p.message)
    notifySuccess("Runtime Installed", p.message)
    // A fresh install lands as "installed" + stopped: start it so the studio is warm.
    store.maybeAutoStartComfy()
  } else if (p.stage === "error") {
    store.setRuntimeMessage(p.message)
    store.setComfyHealthy(false)
    // Same id as the start spinner, so it becomes this error instead of sticking.
    notifyHostError(p.message, FAILED_TITLE.runtime, { id: RUNTIME_TOAST_ID })
  } else {
    store.setRuntimeMessage("ComfyUI install cancelled")
  }
}

/**
 * Bind `catalog://progress`: the one event every Catalog row (Blueprint, LoRA variant,
 * upscale model or node, Prompt Tools, the ComfyUI runtime) sends when its install job is
 * done, fails or is cancelled. A cancel needs no toast (Downloads shows it); lists reload on
 * their own `*://updated` events, which follow this one.
 */
export function registerCatalogListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  handles.add(
    onCatalogProgress((p) => {
      if (p.spec.kind === "control-model") {
        // A finished, failed or cancelled job may have left files: list both again (the
        // ControlNet picker reads the folder, the catalog its install state). Each load
        // shows its own failure.
        getStore()
          .refreshControlModels(p.spec.id)
          .catch(() => {})
      }
      if (p.spec.kind === "runtime") {
        runtimeInstallEnded(p, getStore)
      } else if (p.stage === "error") {
        notifyHostError(p.message, FAILED_TITLE[p.spec.kind])
      } else if (p.stage === "done") {
        const toast = readyToast(p, getStore().loraPacks)
        if (toast) notifySuccess(toast.title, toast.description)
      }
    })
  )
}
