"use client"

import {
  Select,
  SelectItem,
  SelectPopup,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Slider } from "@/components/ui/slider"
import { Switch } from "@/components/ui/switch"
import { InstalledNode } from "./installed-node"
import { RefineInstallButton } from "./refine-install-button"
import { RefineSelectLabel } from "./refine-select-label"

/** USDU toggle/scale/steps props; install kicks when enabling a missing node. */
export type RefineUsduControlsProps = {
  usduEnabled: boolean
  onUsduEnabledChange: (enabled: boolean) => void
  usduScale: 2 | 4
  onUsduScaleChange: (scale: 2 | 4) => void
  usduSteps: number
  onUsduStepsChange: (steps: number) => void
  usduDenoise: number
  onUsduDenoiseChange: (denoise: number) => void
  usduReady: boolean
  usduInstalling: boolean
  usduQueued: boolean
  usduBusy: boolean
  turboArch: boolean
  disabled?: boolean
  onEnsureUsdu: () => void
  /**
   * Uninstall the node (shows its own outcome). Left out, an installed node
   * offers no Uninstall here.
   */
  onUninstallUsdu?: () => Promise<void>
}

/** USDU toggle, scale, steps and denoise (same meaning on every arch). Enabling a missing node kicks install. */
export function RefineUsduControls({
  usduEnabled,
  onUsduEnabledChange,
  usduScale,
  onUsduScaleChange,
  usduSteps,
  onUsduStepsChange,
  usduDenoise,
  onUsduDenoiseChange,
  usduReady,
  usduInstalling,
  usduQueued,
  usduBusy,
  turboArch,
  disabled,
  onEnsureUsdu,
  onUninstallUsdu,
}: RefineUsduControlsProps) {
  const scaleItems = [
    { value: "2", label: "2×" },
    { value: "4", label: "4×" },
  ]
  const scaleValue =
    scaleItems.find((i) => i.value === String(usduScale)) ?? scaleItems[0]

  return (
    <div className="flex flex-col gap-3 border-t border-border/60 pt-3">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium tracking-tight">
            Ultimate SD Upscale
          </p>
          <p className="text-3xs text-muted-foreground">
            {turboArch
              ? "Redraws the enlarged image tile by tile to add detail. Fast models overdo it easily, so keep Denoise low."
              : "Redraws the enlarged image tile by tile to add detail."}
            {!usduReady
              ? usduInstalling
                ? " Downloading…"
                : usduQueued
                  ? " Queued…"
                  : " Not installed yet."
              : null}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {!usduReady ? (
            <RefineInstallButton
              installing={usduInstalling}
              queued={usduQueued}
              busy={usduBusy}
              disabled={disabled}
              downloadLabel="Install Ultimate SD Upscale"
              downloadAriaLabel="Install Ultimate SD Upscale"
              queuedAriaLabel="Ultimate SD Upscale queued"
              installingAriaLabel="Downloading Ultimate SD Upscale"
              onInstall={onEnsureUsdu}
            />
          ) : null}
          <Switch
            checked={usduEnabled}
            disabled={disabled}
            onCheckedChange={(next) => {
              onUsduEnabledChange(next)
              if (next && !usduReady) onEnsureUsdu()
            }}
            aria-label="Ultimate SD Upscale"
          />
        </div>
      </div>

      {usduEnabled ? (
        <div className="flex flex-col gap-3">
          <div className="flex flex-col gap-1">
            <Select
              items={scaleItems}
              value={scaleValue}
              onValueChange={(item) => {
                if (item?.value === "4") onUsduScaleChange(4)
                else if (item?.value === "2") onUsduScaleChange(2)
              }}
              disabled={disabled}
            >
              <RefineSelectLabel>Scale</RefineSelectLabel>
              <SelectTrigger size="sm" className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectPopup alignItemWithTrigger={false}>
                {scaleItems.map((item) => (
                  <SelectItem key={item.value} value={item}>
                    {item.label}
                  </SelectItem>
                ))}
              </SelectPopup>
            </Select>
          </div>

          <div className="flex w-full flex-col gap-1.5">
            <div className="flex items-center justify-between gap-2">
              <span className="text-3xs text-muted-foreground">Steps</span>
              <span className="font-mono text-xs text-foreground tabular-nums">
                {Math.round(usduSteps)}
              </span>
            </div>
            <Slider
              className="w-full min-w-0 [&_[data-slot=slider-control]]:min-h-4 [&_[data-slot=slider-control]]:min-w-0! [&_[data-slot=slider-control]]:items-center"
              aria-label="Ultimate SD Upscale steps"
              min={1}
              max={40}
              step={1}
              value={[usduSteps]}
              disabled={disabled}
              onValueChange={(nextValue) => {
                const next = Array.isArray(nextValue) ? nextValue[0] : nextValue
                if (typeof next !== "number") return
                onUsduStepsChange(next)
              }}
            />
          </div>

          <div className="flex w-full flex-col gap-1.5">
            <div className="flex items-center justify-between gap-2">
              <span className="text-3xs text-muted-foreground">Denoise</span>
              <span className="font-mono text-xs text-foreground tabular-nums">
                {usduDenoise.toFixed(2)}
              </span>
            </div>
            <Slider
              className="w-full min-w-0 [&_[data-slot=slider-control]]:min-h-4 [&_[data-slot=slider-control]]:min-w-0! [&_[data-slot=slider-control]]:items-center"
              aria-label="Ultimate SD Upscale denoise"
              min={0.05}
              max={0.75}
              step={0.01}
              value={[usduDenoise]}
              disabled={disabled}
              onValueChange={(nextValue) => {
                const next = Array.isArray(nextValue) ? nextValue[0] : nextValue
                if (typeof next !== "number") return
                onUsduDenoiseChange(next)
              }}
            />
          </div>
        </div>
      ) : null}

      {usduReady && onUninstallUsdu ? (
        <InstalledNode
          name="Ultimate SD Upscale"
          description="This deletes the node from ComfyUI. Refine and Upscale install it again the next time they use it."
          onUninstall={onUninstallUsdu}
          disabled={disabled}
        />
      ) : null}
    </div>
  )
}
