"use client"

import { CpuIcon } from "lucide-react"
import { useState } from "react"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogPanel,
  DialogPopup,
  DialogTitle,
} from "@/components/ui/dialog"
import { OptionCard } from "@/components/shell/onboarding/option-card"
import { SectionLabel } from "@/components/shell/section-label"
import { explainError } from "@/lib/explain-error"
import type { GpuAdapter, GpuVendor } from "@/lib/host"

/** Display name for each GPU vendor id. */
export const GPU_VENDOR_LABEL: Record<GpuVendor, string> = {
  nvidia: "NVIDIA",
  amd: "AMD",
  intel: "Intel",
}

/** One GPU vendor choice: the vendor id and a representative adapter. */
export type GpuVendorOption = {
  vendor: GpuVendor
  adapter: GpuAdapter
}

/** Vendor preference when cards are otherwise equal: NVIDIA is the tested path. */
const VENDOR_ORDER: GpuVendor[] = ["nvidia", "amd", "intel"]

/** AMD and Intel ComfyUI builds are experimental; only NVIDIA is tested end to end. */
export function isExperimentalVendor(vendor: GpuVendor): boolean {
  return vendor !== "nvidia"
}

/**
 * The text inside one vendor option (dialog and first-run GPU step): vendor, Recommended /
 * Experimental tags, the card, and why it can't run when it can't.
 */
export function GpuVendorOptionDetails({
  option: { vendor, adapter },
  recommended,
}: {
  option: GpuVendorOption
  recommended: boolean
}) {
  return (
    <>
      <span className="flex w-full items-center justify-between gap-2">
        <span className="font-medium">{GPU_VENDOR_LABEL[vendor]}</span>
        <span className="flex items-center gap-2">
          {isExperimentalVendor(vendor) ? (
            <SectionLabel as="span">Experimental</SectionLabel>
          ) : null}
          {recommended ? (
            <SectionLabel as="span" className="text-foreground">
              Recommended
            </SectionLabel>
          ) : null}
        </span>
      </span>
      <span className="text-xs text-muted-foreground">
        {adapter.name}
        {adapter.memoryTotal ? ` · ${adapter.memoryTotal}` : ""}
      </span>
      {adapter.unsupportedReason ? (
        <span className="text-xs text-destructive">
          Not supported: {adapter.unsupportedReason}
        </span>
      ) : null}
    </>
  )
}

/** The first option is recommended, unless even it can't run a build. */
export function isRecommendedOption(
  options: GpuVendorOption[],
  index: number
): boolean {
  return index === 0 && !options[0]?.adapter.unsupportedReason
}

/**
 * The pick-one list of GPU vendors, shared by the dialog and the first-run GPU step so the
 * two can't drift: one option card per vendor, best first, the first marked Recommended.
 */
export function GpuVendorOptionList({
  options,
  selected,
  disabled,
  onSelect,
}: {
  options: GpuVendorOption[]
  selected: GpuVendor | null
  disabled?: boolean
  onSelect: (vendor: GpuVendor) => void
}) {
  return (
    <div className="flex flex-col gap-2">
      {options.map((option, index) => (
        <OptionCard
          key={option.vendor}
          selected={selected === option.vendor}
          disabled={disabled}
          onSelect={() => onSelect(option.vendor)}
        >
          <GpuVendorOptionDetails
            option={option}
            recommended={isRecommendedOption(options, index)}
          />
        </OptionCard>
      ))}
    </div>
  )
}

type GpuVendorDialogProps = {
  open: boolean
  /** Cancel, Escape and × all close it; a closed dialog chooses nothing. */
  onOpenChange: (open: boolean) => void
  options: GpuVendorOption[]
  initialVendor?: GpuVendor | null
  /** Saves the choice. A rejection shows in the dialog, which stays open for a retry. */
  onConfirm: (vendor: GpuVendor) => Promise<void>
}

/** Parse strings like `16376 MiB` / `16 GB` → MiB for sorting. */
export function parseMemoryMib(memoryTotal: string | null | undefined): number {
  if (!memoryTotal) return 0
  const match = memoryTotal.trim().match(/^([\d.]+)\s*(mi?b|gi?b|ti?b)?/i)
  if (!match) return 0
  const n = Number(match[1])
  if (!Number.isFinite(n)) return 0
  const unit = (match[2] ?? "mib").toLowerCase()
  if (unit.startsWith("t")) return n * 1024 * 1024
  if (unit.startsWith("g")) return n * 1024
  return n
}

/**
 * Pick among GPU vendors on a multi-vendor PC (Settings, or an install that needs one).
 * First run asks in its own GPU step instead. Always dismissible: closing it picks nothing.
 */
export function GpuVendorDialog({
  open,
  onOpenChange,
  options,
  initialVendor,
  onConfirm,
}: GpuVendorDialogProps) {
  const recommended = options[0]?.vendor ?? null
  const startingVendor =
    (initialVendor && options.some((o) => o.vendor === initialVendor)
      ? initialVendor
      : null) ?? recommended
  const [selected, setSelected] = useState<GpuVendor | null>(startingVendor)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)
  // The dialog stays mounted while closed, so start each opening from the current saved
  // vendor instead of whatever was picked (or loaded) last time.
  const [wasOpen, setWasOpen] = useState(open)
  if (open !== wasOpen) {
    setWasOpen(open)
    if (open) {
      setSelected(startingVendor)
      setError(null)
    }
  }

  function handleConfirm() {
    if (!selected) return
    setBusy(true)
    setError(null)
    onConfirm(selected)
      .catch((e: unknown) => {
        // The save failed: say why here and keep the dialog open for another try.
        setError(explainError(e, "Couldn't save your GPU choice").message)
      })
      .finally(() => setBusy(false))
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogPopup className="max-w-md" showCloseButton>
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <CpuIcon className="size-5 text-muted-foreground" />
            Choose your GPU
          </DialogTitle>
          <DialogDescription>
            This PC has more than one GPU vendor. Pick which one Open Gen Studio
            should use for the ComfyUI runtime. NVIDIA is the tested path; AMD
            and Intel are experimental. You can change this later in Settings.
          </DialogDescription>
        </DialogHeader>
        <DialogPanel className="flex flex-col gap-2">
          <GpuVendorOptionList
            options={options}
            selected={selected}
            disabled={busy}
            onSelect={(vendor) => {
              setSelected(vendor)
              setError(null)
            }}
          />
          {error ? (
            <p role="alert" className="text-xs text-destructive">
              Could not save your GPU choice: {error}
            </p>
          ) : null}
        </DialogPanel>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            disabled={busy}
            onClick={() => onOpenChange(false)}
          >
            Cancel
          </Button>
          <Button
            type="button"
            disabled={!selected || busy}
            onClick={handleConfirm}
          >
            {busy ? "Saving…" : "Continue"}
          </Button>
        </DialogFooter>
      </DialogPopup>
    </Dialog>
  )
}

/** Positive when `a` is the better card to stand for its vendor: runs a build, discrete, more VRAM. */
function compareAdapters(a: GpuAdapter, b: GpuAdapter): number {
  return (
    Number(!a.unsupportedReason) - Number(!b.unsupportedReason) ||
    Number(!a.integrated) - Number(!b.integrated) ||
    parseMemoryMib(a.memoryTotal) - parseMemoryMib(b.memoryTotal)
  )
}

/**
 * One representative adapter per vendor, best first: cards that can run a build, then
 * discrete cards, then NVIDIA before AMD before Intel. VRAM never puts AMD ahead of NVIDIA;
 * it only picks each vendor's card. Matches the vendor detection recommends.
 */
export function vendorOptionsFromAdapters(
  adapters: GpuAdapter[]
): GpuVendorOption[] {
  const bestByVendor = new Map<GpuVendor, GpuAdapter>()
  for (const adapter of adapters) {
    const prev = bestByVendor.get(adapter.vendor)
    if (!prev || compareAdapters(adapter, prev) > 0) {
      bestByVendor.set(adapter.vendor, adapter)
    }
  }
  return [...bestByVendor.entries()]
    .map(([vendor, adapter]) => ({ vendor, adapter }))
    .toSorted(
      (a, b) =>
        Number(!b.adapter.unsupportedReason) -
          Number(!a.adapter.unsupportedReason) ||
        Number(!b.adapter.integrated) - Number(!a.adapter.integrated) ||
        VENDOR_ORDER.indexOf(a.vendor) - VENDOR_ORDER.indexOf(b.vendor)
    )
}
