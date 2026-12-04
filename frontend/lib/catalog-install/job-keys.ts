import { isRecipeArch } from "@/lib/arch"
import type { DownloadKind } from "@/lib/host"
import type { CatalogRow } from "./types"

/** Strip `blueprint:` jobKey prefix to a catalog id; null if the prefix is absent. */
export function blueprintIdFromJobKey(jobKey: string): string | null {
  return jobKey.startsWith("blueprint:")
    ? jobKey.slice("blueprint:".length)
    : null
}

/** Strip `lora:` jobKey prefix to the pack key; null if not a LoRA job. */
export function loraKeyFromJobKey(jobKey: string): string | null {
  return jobKey.startsWith("lora:") ? jobKey.slice("lora:".length) : null
}

/** Strip `upscale:` jobKey prefix to a catalog upscale id. */
export function upscaleIdFromJobKey(jobKey: string): string | null {
  return jobKey.startsWith("upscale:") ? jobKey.slice("upscale:".length) : null
}

/** Shared Qwen-VL install job key prefix used by Prompt Tools providers. */
export function promptToolsModelIdFromJobKey(jobKey: string): string | null {
  return jobKey.startsWith("prompt-tools:")
    ? jobKey.slice("prompt-tools:".length)
    : null
}

/** True when the download belongs to Prompt Tools (Qwen-VL) rather than Catalog. */
export function isPromptToolsJobKey(jobKey: string): boolean {
  return jobKey.startsWith("prompt-tools:")
}

/**
 * The Catalog row a download job installs, so a failed or cancelled job can be started
 * again the way its card would. Null when the key doesn't match its kind.
 */
export function catalogRowFromJob(job: {
  kind: DownloadKind
  jobKey: string
}): CatalogRow | null {
  switch (job.kind) {
    case "blueprint": {
      const id = blueprintIdFromJobKey(job.jobKey)
      return id ? { kind: "blueprint", id } : null
    }
    case "lora": {
      // `id:arch`; the id itself may hold colons.
      const key = loraKeyFromJobKey(job.jobKey) ?? ""
      const cut = key.lastIndexOf(":")
      const id = key.slice(0, cut)
      const arch = key.slice(cut + 1)
      return cut > 0 && isRecipeArch(arch) ? { kind: "lora", id, arch } : null
    }
    case "upscale": {
      const id = upscaleIdFromJobKey(job.jobKey)
      return id ? { kind: "upscale", id } : null
    }
    case "promptTools":
      // Every Prompt Tools provider shares one install job.
      return isPromptToolsJobKey(job.jobKey)
        ? { kind: "promptTools", provider: "qwenvl" }
        : null
    case "runtime": {
      const engine = job.jobKey.startsWith("runtime:")
        ? job.jobKey.slice("runtime:".length)
        : ""
      return engine ? { kind: "runtime", engine } : null
    }
  }
}

/** True for Civitai CDN / page URLs (token gate uses this). */
export function isCivitaiUrl(url: string): boolean {
  const lower = url.toLowerCase()
  return lower.includes("civitai.com") || lower.includes("civitai.red")
}
