"use client"

import { useState } from "react"
import { ImageIcon } from "lucide-react"
import { VramFitBadge } from "@/components/libraries/vram-fit-badge"
import {
  OnboardingErrorAlert,
  OnboardingHostErrorAlert,
} from "@/components/shell/onboarding-error-alert"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import { partitionRecommended, recommendedBlurb } from "@/lib/first-run"
import { formatBytes } from "@/lib/format"
import {
  blueprintVramFit,
  vramRequirementLabel,
  type VramFit,
} from "@/lib/hardware-fit"
import { gallerySrc, type Blueprint } from "@/lib/host"
import { cn } from "@/lib/utils"
import { SelectionMark } from "./option-card"
import { OnboardingStepFrame, useStageBusy } from "./step-frame"

/**
 * Blueprint step: pick the first Official Blueprint to install. Each card shows its
 * download size, VRAM need and whether it fits the detected GPU; Recommended only lists
 * picks that fit. An empty Catalog shows its load error with Retry instead of an empty grid.
 */
export function BlueprintStep({
  catalog,
  catalogError,
  vramGb,
  sizesProbing,
  selectedId,
  onSelect,
  onRetryCatalog,
  onContinue,
  onBack,
}: {
  catalog: Blueprint[]
  catalogError: string | null
  /** Detected VRAM in GB; null when unknown (no fit badges, every featured pick shown). */
  vramGb: number | null
  /** Download sizes are still being looked up. */
  sizesProbing: boolean
  selectedId: string | null
  onSelect: (id: string) => void
  /** Reload the Catalog; resolves once it is done (whether or not it worked). */
  onRetryCatalog: () => Promise<void>
  onContinue: () => void
  onBack: () => void
}) {
  const stageBusy = useStageBusy()
  const [retrying, setRetrying] = useState(false)
  const { recommended, rest } = partitionRecommended(catalog, vramGb)
  const card = { vramGb, sizesProbing, selectedId, onSelect }

  async function retry() {
    setRetrying(true)
    try {
      await onRetryCatalog()
    } finally {
      setRetrying(false)
    }
  }

  return (
    <OnboardingStepFrame
      step="blueprint"
      title="Pick your first Blueprint"
      wide
      onBack={onBack}
      primary={
        <Button
          type="button"
          disabled={
            !selectedId ||
            !catalog.some((b) => b.id === selectedId) ||
            stageBusy
          }
          onClick={onContinue}
        >
          Continue
        </Button>
      }
    >
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <p className="shrink-0 text-center text-sm text-muted-foreground">
          {recommended.length > 0 || catalog.length === 0
            ? "Official Blueprints only. Start with a recommended pick."
            : "Official Blueprints only. None of our usual picks fit your GPU, so choose one marked “Fits your GPU”."}
          <br />
          You can install more later from the library.
        </p>
        {catalog.length === 0 ? (
          <div className="mx-auto flex w-full max-w-lg flex-col items-center gap-3">
            {catalogError ? (
              <OnboardingHostErrorAlert
                error={catalogError}
                fallbackTitle="Could not load Blueprints"
              />
            ) : (
              <OnboardingErrorAlert
                title="No Blueprints found"
                description="No Official Blueprints are available right now. Try again, or restart the app."
              />
            )}
            <Button
              type="button"
              variant="outline"
              disabled={retrying || stageBusy}
              onClick={() => void retry()}
            >
              {retrying ? "Retrying…" : "Retry"}
            </Button>
          </div>
        ) : null}
        <div className="relative min-h-0 flex-1">
          <ScrollArea className="absolute inset-0" scrollFade scrollbarGutter>
            <div className="space-y-5 pb-2">
              {recommended.length > 0 ? (
                <BlueprintGridSection
                  title="Recommended"
                  items={recommended}
                  blurbFor={recommendedBlurb}
                  {...card}
                />
              ) : null}
              {rest.length > 0 ? (
                <BlueprintGridSection
                  title="More Official"
                  items={rest}
                  {...card}
                />
              ) : null}
            </div>
          </ScrollArea>
        </div>
      </div>
    </OnboardingStepFrame>
  )
}

function BlueprintGridSection({
  title,
  items,
  vramGb,
  sizesProbing,
  selectedId,
  onSelect,
  blurbFor,
}: {
  title: string
  items: Blueprint[]
  vramGb: number | null
  sizesProbing: boolean
  selectedId: string | null
  onSelect: (id: string) => void
  blurbFor?: (id: string) => string | null
}) {
  return (
    <section className="flex flex-col gap-3">
      <p className="text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">
        {title}
      </p>
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
        {items.map((bp) => (
          <BlueprintChoice
            key={bp.id}
            bp={bp}
            description={blurbFor?.(bp.id) ?? bp.description}
            fit={blueprintVramFit(bp.minimumVramGb, vramGb)}
            sizesProbing={sizesProbing}
            selected={selectedId === bp.id}
            onSelect={() => onSelect(bp.id)}
          />
        ))}
      </div>
    </section>
  )
}

function BlueprintChoice({
  bp,
  description,
  fit,
  sizesProbing,
  selected,
  onSelect,
}: {
  bp: Blueprint
  description: string
  fit: VramFit | null
  sizesProbing: boolean
  selected: boolean
  onSelect: () => void
}) {
  const facts = [
    bp.totalSizeBytes != null
      ? `${formatBytes(bp.totalSizeBytes)} download`
      : sizesProbing
        ? "Checking size…"
        : null,
    vramRequirementLabel(bp.minimumVramGb),
  ].filter(Boolean)
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onSelect}
      className={cn(
        "group flex flex-col overflow-hidden rounded-xl border bg-card text-left transition-colors",
        selected
          ? "border-primary ring-1 ring-primary/40"
          : "border-border hover:border-white/20"
      )}
    >
      <span className="relative aspect-[4/3] w-full overflow-hidden bg-muted">
        {bp.thumbnailPath ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={gallerySrc(bp.thumbnailPath)}
            alt=""
            className="absolute inset-0 size-full object-cover motion-safe:transition-transform motion-safe:duration-300 motion-safe:group-hover:scale-[1.02]"
          />
        ) : (
          <span className="absolute inset-0 flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-950">
            <ImageIcon
              className="size-8 text-muted-foreground opacity-40"
              aria-hidden
            />
          </span>
        )}
        {selected ? (
          <SelectionMark
            selected
            className="absolute top-2 right-2 size-5 shadow-sm"
          />
        ) : null}
        <VramFitBadge
          fit={fit}
          className="absolute bottom-2 left-2 backdrop-blur-sm"
        />
      </span>
      <span className="flex flex-col gap-0.5 p-2.5">
        <span className="line-clamp-1 text-sm font-medium">{bp.name}</span>
        {description ? (
          <span className="line-clamp-2 text-xs text-muted-foreground">
            {description}
          </span>
        ) : null}
        {facts.length > 0 ? (
          <span className="font-mono text-[11px] text-muted-foreground">
            {facts.join(" · ")}
          </span>
        ) : null}
      </span>
    </button>
  )
}
