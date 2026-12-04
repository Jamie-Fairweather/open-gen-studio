import {
  listLoras,
  onLoraProgress,
  onLorasUpdated,
  onPromptToolsProgress,
  onUpscaleProgress,
  onUpscalersUpdated,
  type LoraPack,
  type LoraProgress,
} from "@/lib/host"
import { archLabel } from "@/lib/creator-arches"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifySuccess } from "@/lib/notify"
import {
  refreshUpscaleCatalog,
  type GetStore,
  type HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/** "LoRA ready" toast line: the pack's name and the arch's display name, not raw ids. */
export function loraReadyDescription(
  packs: readonly LoraPack[],
  p: Pick<LoraProgress, "loraId" | "arch">
): string {
  const name = packs.find((pack) => pack.id === p.loraId)?.name || p.loraId
  return `${name} · ${archLabel(p.arch)}`
}

/** Bind LoRA, upscaler, and prompt-tools host events; writes catalog state into the store. */
export function registerModelListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  handles.add(
    onLorasUpdated(() => {
      void listLoras()
        .then((packs) => getStore().setLoraPacks(packs))
        .catch((e) =>
          notifyError(e instanceof Error ? e.message : String(e), "LoRAs")
        )
    })
  )

  handles.add(
    onUpscalersUpdated(() => {
      refreshUpscaleCatalog(getStore)
    })
  )

  handles.add(
    // One per upscale job, when it ends: a custom node installed inside another job
    // (QwenVL for Prompt Tools) sends none. A cancel needs no toast; Downloads shows it.
    onUpscaleProgress((p) => {
      if (p.stage === "error") {
        notifyHostError(p.message, "Upscale install failed")
      } else if (p.stage === "done") {
        // ComfyUI restarts itself to load a new node, so there is nothing to ask of anyone.
        notifySuccess(
          p.modelId === "usdu"
            ? "Ultimate SD Upscale ready"
            : p.modelId === "supir"
              ? "SUPIR ready"
              : p.modelId.startsWith("supir-")
                ? "SUPIR weights ready"
                : "Upscale model ready"
        )
      }
      // The catalog reloads on `upscale://updated`, which follows every end.
    })
  )

  handles.add(
    // Install only: a tool run reports on `jobs://progress` under its own job id.
    onPromptToolsProgress((p) => {
      if (p.stage === "error") {
        notifyHostError(p.message, "Prompt Tools install failed")
      }
    })
  )

  handles.add(
    // One per LoRA job, when it ends. A cancel needs no toast; Downloads shows it.
    onLoraProgress((p) => {
      if (p.stage === "error") {
        notifyHostError(p.message, "LoRA install failed")
      } else if (p.stage === "done") {
        // The catalog reloads on `loras://updated`, which follows every end.
        notifySuccess(
          "LoRA ready",
          loraReadyDescription(getStore().loraPacks, p)
        )
      }
    })
  )
}
