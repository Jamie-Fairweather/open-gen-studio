"use client"

import { useState } from "react"
import {
  GpuVendorOptionDetails,
  isRecommendedOption,
  vendorOptionsFromAdapters,
} from "@/components/dialogs/gpu-vendor-dialog"
import { OnboardingHostErrorAlert } from "@/components/shell/onboarding-error-alert"
import { SETTING_GPU_VENDOR } from "@/components/studio/slices/setting-keys"
import { Button } from "@/components/ui/button"
import { setSetting, type GpuInfo, type GpuVendor } from "@/lib/host"
import { OptionCard } from "./option-card"
import { OnboardingStepFrame, useStageBusy } from "./step-frame"

/**
 * GPU step: shown only when two vendors each have a usable discrete card (an iGPU next to
 * a discrete card never asks). Starts on the saved vendor, else the recommended (first)
 * one, which prefers NVIDIA.
 */
export function GpuStep({
  gpu,
  savedVendor,
  onSaved,
  onBack,
}: {
  gpu: GpuInfo | null
  /** The vendor saved before (any string; ignored unless this PC offers it). */
  savedVendor: string | null
  /** The vendor is saved: go on. */
  onSaved: (vendor: GpuVendor) => Promise<void>
  onBack: () => void
}) {
  const stageBusy = useStageBusy()
  const options = gpu ? vendorOptionsFromAdapters(gpu.adapters) : []
  const [selected, setSelected] = useState<string | null>(savedVendor)
  const choice =
    options.find((o) => o.vendor === selected)?.vendor ??
    options[0]?.vendor ??
    null
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function confirm() {
    if (!choice) return
    setError(null)
    setBusy(true)
    try {
      await setSetting(SETTING_GPU_VENDOR, choice)
      await onSaved(choice)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <OnboardingStepFrame
      step="gpu"
      title="Choose your GPU"
      onBack={onBack}
      backDisabled={busy}
      primary={
        <Button
          type="button"
          disabled={!choice || busy || stageBusy}
          onClick={() => void confirm()}
        >
          {busy ? "Saving…" : "Continue"}
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-center text-sm text-muted-foreground">
          This PC has graphics cards from more than one vendor. Pick which one
          to use for generation. NVIDIA is the tested path; AMD and Intel are
          experimental.
          <br />
          You can change your GPU selection later in Settings.
        </p>
        <div className="flex flex-col gap-2">
          {options.map((option, index) => (
            <OptionCard
              key={option.vendor}
              selected={choice === option.vendor}
              disabled={busy}
              onSelect={() => setSelected(option.vendor)}
            >
              <GpuVendorOptionDetails
                option={option}
                recommended={isRecommendedOption(options, index)}
              />
            </OptionCard>
          ))}
        </div>
        {error ? (
          <OnboardingHostErrorAlert
            fallbackTitle="Could not save GPU"
            error={error}
          />
        ) : null}
      </div>
    </OnboardingStepFrame>
  )
}
