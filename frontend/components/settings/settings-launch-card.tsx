"use client"

import { useId } from "react"
import { Button } from "@/components/ui/button"
import {
  Select,
  SelectItem,
  SelectPopup,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Switch } from "@/components/ui/switch"
import type { ComfyLaunchState, GpuAdapter, LaunchOptions } from "@/lib/host"

type CudaDeviceItem = { value: number | null; label: string }

/**
 * NVIDIA cards ComfyUI can be pinned to, in `--cuda-device` order (PCI bus order, which is
 * normally also their `nvidia-smi` index).
 * Cards without an index (AMD, Intel, or nvidia-smi didn't answer) can't be picked.
 */
export function cudaCards(adapters: readonly GpuAdapter[]): GpuAdapter[] {
  return adapters
    .filter((a) => a.vendor === "nvidia" && a.cudaIndex !== null)
    .sort((a, b) => (a.cudaIndex ?? 0) - (b.cudaIndex ?? 0))
}

function cudaDeviceItems(
  cards: readonly GpuAdapter[],
  saved: number | null
): CudaDeviceItem[] {
  const items: CudaDeviceItem[] = [
    // The host runs ComfyUI on the NVIDIA card with the most VRAM, the one its advice is about.
    { value: null, label: "Automatic (the card with the most VRAM)" },
    ...cards.map((card) => ({
      value: card.cudaIndex,
      label: `GPU ${card.cudaIndex}: ${card.name}`,
    })),
  ]
  // A saved card that is gone (removed, or another PC) stays visible so it can be cleared.
  if (saved !== null && !items.some((item) => item.value === saved)) {
    items.push({ value: saved, label: `GPU ${saved} (not found)` })
  }
  return items
}

/** Settings card props: ComfyUI launch options. */
export type SettingsLaunchCardProps = {
  launch: ComfyLaunchState
  /** Every detected GPU adapter; the card offers the NVIDIA ones with an index. */
  adapters: readonly GpuAdapter[]
  saving: boolean
  /** ComfyUI is installing, starting or stopping. */
  runtimeBusy: boolean
  /** Generate / Prompt Tools jobs running or waiting; Restart now would pause the running one. */
  activeJobCount: number
  onChange: (next: LaunchOptions) => void
  onRestart: () => void
}

/**
 * Low-VRAM mode, which NVIDIA card ComfyUI runs on, and whether saved images embed the prompt.
 * They apply when ComfyUI starts: a running one restarts with them before the next job, or now.
 */
export function SettingsLaunchCard({
  launch,
  adapters,
  saving,
  runtimeBusy,
  activeJobCount,
  onChange,
  onRestart,
}: SettingsLaunchCardProps) {
  const lowVramId = useId()
  const gpuId = useId()
  const metadataId = useId()
  const { saved } = launch
  const cards = cudaCards(adapters)
  const deviceItems = cudaDeviceItems(cards, saved.cudaDevice)
  // One card (or none): nothing to choose, unless a stale choice needs clearing.
  const showGpu = cards.length >= 2 || saved.cudaDevice !== null
  const deviceItem =
    deviceItems.find((item) => item.value === saved.cudaDevice) ??
    deviceItems[0]

  return (
    <div className="rounded-xl border p-4">
      <p className="font-medium">ComfyUI launch options</p>
      <p className="mt-1 text-2xs text-muted-foreground">
        These apply when ComfyUI starts.
      </p>

      <div className="mt-3 flex items-start justify-between gap-3">
        <div className="text-xs">
          <p id={lowVramId} className="text-foreground">
            Low-VRAM mode
          </p>
          <p className="mt-0.5 text-muted-foreground">
            For 6-8 GB cards that run out of memory. Slower, because less of
            each model sits on the GPU at once.
          </p>
        </div>
        <Switch
          checked={saved.lowVram}
          disabled={saving}
          onCheckedChange={(lowVram) => onChange({ ...saved, lowVram })}
          aria-labelledby={lowVramId}
        />
      </div>

      {showGpu ? (
        <div className="mt-3 flex flex-col gap-1.5 text-xs">
          <span id={gpuId} className="text-foreground">
            GPU for ComfyUI
          </span>
          <Select
            items={deviceItems}
            value={deviceItem}
            onValueChange={(item) => {
              if (!item) return
              onChange({ ...saved, cudaDevice: item.value })
            }}
            disabled={saving}
          >
            <SelectTrigger size="sm" className="w-full" aria-labelledby={gpuId}>
              <SelectValue />
            </SelectTrigger>
            <SelectPopup alignItemWithTrigger={false}>
              {deviceItems.map((item) => (
                <SelectItem key={item.value ?? "auto"} value={item}>
                  {item.label}
                </SelectItem>
              ))}
            </SelectPopup>
          </Select>
          <span className="text-2xs text-muted-foreground">
            ComfyUI uses only this card. Numbered as nvidia-smi lists them.
          </span>
        </div>
      ) : null}

      <div className="mt-3 flex items-start justify-between gap-3">
        <div className="text-xs">
          <p id={metadataId} className="text-foreground">
            Don&apos;t embed prompt in images
          </p>
          <p className="mt-0.5 text-muted-foreground">
            Saved PNGs won&apos;t carry your prompt and settings, so sharing an
            image doesn&apos;t share them. The Gallery keeps its own copy, but
            an image put back from the Recycle Bin comes back without them.
          </p>
        </div>
        <Switch
          checked={saved.disableMetadata}
          disabled={saving}
          onCheckedChange={(disableMetadata) =>
            onChange({ ...saved, disableMetadata })
          }
          aria-labelledby={metadataId}
        />
      </div>

      {launch.restartNeeded ? (
        <div className="mt-3 rounded-lg border border-warning/40 bg-warning/8 p-3 text-xs">
          <p className="text-warning-foreground">
            ComfyUI is still running with the old options. It restarts with the
            new ones before your next generation.
          </p>
          {activeJobCount > 0 ? null : (
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="mt-2"
              disabled={runtimeBusy}
              onClick={onRestart}
            >
              Restart ComfyUI now
            </Button>
          )}
        </div>
      ) : null}
    </div>
  )
}
