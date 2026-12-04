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
import type {
  GpuInfo,
  GpuVendor,
  NvidiaVariant,
  PortableKind,
} from "@/lib/host"

const VENDOR_LABEL: Record<GpuVendor, string> = {
  nvidia: "NVIDIA",
  amd: "AMD",
  intel: "Intel",
}

/** Plain name of each ComfyUI GPU build. */
const BUILD_LABEL: Record<PortableKind, string> = {
  nvidiaModern: "NVIDIA, for newer cards (CUDA 13)",
  nvidiaCu126: "NVIDIA, for older cards (CUDA 12.6)",
  amd: "AMD",
  intel: "Intel",
}

type NvidiaOverrideItem = {
  value: "auto" | NvidiaVariant
  label: string
}

const NVIDIA_OVERRIDE_ITEMS: NvidiaOverrideItem[] = [
  { value: "auto", label: "Automatic (recommended)" },
  { value: "modern", label: "Newer cards (CUDA 13)" },
  { value: "cu126", label: "Older cards (CUDA 12.6)" },
]

function nvidiaOverrideItem(value: "" | NvidiaVariant): NvidiaOverrideItem {
  return (
    NVIDIA_OVERRIDE_ITEMS.find((item) => item.value === (value || "auto")) ??
    NVIDIA_OVERRIDE_ITEMS[0]
  )
}

/** Plain name of an NVIDIA build choice ("" is automatic), as the picker shows it. */
export function nvidiaOverrideLabel(value: "" | NvidiaVariant): string {
  return nvidiaOverrideItem(value).label
}

/** Settings card props: GPU readout and the NVIDIA build choice. */
export type SettingsGpuCardProps = {
  gpu: GpuInfo | null
  activeVendor: GpuVendor | null
  activeAdapter: GpuInfo["adapters"][number] | null
  /** Build of the ComfyUI on disk (from its pin marker), not what detection would pick. */
  installedBuild: PortableKind | null
  /** Build the next install uses (backend's saved choice / override / detection). */
  expectedBuild: PortableKind | null
  nvidiaOverride: "" | NvidiaVariant
  canChangeVendor: boolean
  overrideBusy: boolean
  onChangeGpu: () => void
  onSaveNvidiaOverride: (next: "" | NvidiaVariant) => void
}

/**
 * GPU readout and the NVIDIA build choice. A build that differs from the installed one is
 * shown as "After reinstall", never as in use: it only applies once ComfyUI is reinstalled.
 * Vendor change is a callback (it reinstalls ComfyUI).
 */
export function SettingsGpuCard({
  gpu,
  activeVendor,
  activeAdapter,
  installedBuild,
  expectedBuild,
  nvidiaOverride,
  canChangeVendor,
  overrideBusy,
  onChangeGpu,
  onSaveNvidiaOverride,
}: SettingsGpuCardProps) {
  const overrideLabelId = useId()
  const overrideNote =
    nvidiaOverride &&
    (expectedBuild === "nvidiaModern" || expectedBuild === "nvidiaCu126")
      ? " (your choice)"
      : ""
  const pendingBuild =
    expectedBuild && expectedBuild !== installedBuild ? expectedBuild : null
  return (
    <div className="rounded-xl border p-4">
      <p className="font-medium">GPU</p>
      {gpu?.available && activeAdapter ? (
        <div className="mt-2 space-y-1 text-xs text-muted-foreground">
          <p>
            Vendor:{" "}
            <span className="text-foreground">
              {activeVendor ? VENDOR_LABEL[activeVendor] : "Unknown"}
            </span>
          </p>
          <p className="text-foreground">{activeAdapter.name}</p>
          {activeAdapter.memoryTotal ? (
            <p>VRAM: {activeAdapter.memoryTotal}</p>
          ) : null}
          {activeAdapter.driverVersion ? (
            <p>Driver: {activeAdapter.driverVersion}</p>
          ) : null}
          {installedBuild ? (
            <p>
              ComfyUI build:{" "}
              <span className="text-foreground">
                {BUILD_LABEL[installedBuild]}
              </span>
              {pendingBuild ? "" : overrideNote}
            </p>
          ) : null}
          {pendingBuild ? (
            <p>
              {installedBuild ? "After reinstall:" : "ComfyUI build:"}{" "}
              <span className="text-foreground">
                {BUILD_LABEL[pendingBuild]}
              </span>
              {overrideNote}
            </p>
          ) : null}
          {pendingBuild && installedBuild ? (
            <p className="text-warning-foreground">
              Not in use yet. Reinstall ComfyUI below to switch. The app also
              offers to switch the next time it starts.
            </p>
          ) : null}
        </div>
      ) : (
        <p className="mt-2 text-xs text-muted-foreground">
          {gpu?.error ?? "No supported GPU detected"}
        </p>
      )}
      <div className="mt-3 flex flex-wrap gap-2">
        {canChangeVendor ? (
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={onChangeGpu}
          >
            Change GPU…
          </Button>
        ) : null}
      </div>
      {activeVendor === "nvidia" ? (
        <div className="mt-3 flex flex-col gap-1.5 text-xs">
          <span id={overrideLabelId} className="text-muted-foreground">
            NVIDIA build
          </span>
          <Select
            items={NVIDIA_OVERRIDE_ITEMS}
            value={nvidiaOverrideItem(nvidiaOverride)}
            onValueChange={(item) => {
              if (!item) return
              onSaveNvidiaOverride(item.value === "auto" ? "" : item.value)
            }}
            disabled={overrideBusy}
          >
            <SelectTrigger
              size="sm"
              className="w-full"
              aria-labelledby={overrideLabelId}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectPopup alignItemWithTrigger={false}>
              {NVIDIA_OVERRIDE_ITEMS.map((item) => (
                <SelectItem key={item.value} value={item}>
                  {item.label}
                </SelectItem>
              ))}
            </SelectPopup>
          </Select>
          <span className="text-[11px] text-muted-foreground">
            Only change this if ComfyUI won&apos;t start on your card. A new
            choice applies after ComfyUI is reinstalled.
          </span>
        </div>
      ) : null}
    </div>
  )
}
