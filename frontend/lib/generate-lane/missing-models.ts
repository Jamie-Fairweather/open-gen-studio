import { loraVariantFor } from "@/lib/arch"
import { sentLoraStack, sentUpscaleModelId } from "./payload"
import type {
  FindMissingModelsInput,
  MissingLora,
  MissingModels,
} from "./types"

/** Whether any LoRA or the upscale model is missing. */
export function hasMissingModels(missing: MissingModels): boolean {
  return missing.loras.length > 0 || missing.upscaler != null
}

/**
 * LoRAs and the upscale model a generate would send that are not installed.
 * Uses the same rules as the payload, so it checks exactly what is sent. An
 * upscale model not in the list yet (still loading) is left to the host.
 */
export function findMissingModels(
  input: FindMissingModelsInput
): MissingModels {
  const arch = input.activeArch
  const loras: MissingLora[] = []
  if (arch) {
    for (const entry of sentLoraStack(input)) {
      const pack = input.loraPacks.find((p) => p.id === entry.id)
      // The file the generate loads, maybe of the arch's family (`sdxl` on Pony).
      const variant = pack ? loraVariantFor(pack.variants, arch) : null
      if (pack && variant && !variant.ready) {
        loras.push({ id: pack.id, name: pack.name, arch: variant.arch })
      }
    }
  }

  const upscaleId = sentUpscaleModelId(input)
  const model = upscaleId
    ? input.upscaleModels.find((m) => m.id === upscaleId)
    : undefined
  const upscaler =
    model && !model.ready ? { id: model.id, name: model.name } : null

  return { loras, upscaler }
}

/** One plain sentence naming what is missing, for the "Install first" toast. */
export function describeMissingModels(missing: MissingModels): string {
  const names = [
    ...missing.loras.map((l) => `${l.name} (LoRA)`),
    ...(missing.upscaler ? [`${missing.upscaler.name} (upscaler)`] : []),
  ]
  const verb = names.length === 1 ? "isn't" : "aren't"
  return `${names.join(", ")} ${verb} installed yet. Install, then Generate again.`
}
