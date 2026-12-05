"use client"

import {
  archLabel,
  isRecipeArch,
  loraVariantFor,
  type RecipeArch,
} from "@/lib/arch"
import { DownloadIcon, PlusIcon, XIcon } from "lucide-react"
import { Fragment, useMemo } from "react"
import { Button } from "@/components/ui/button"
import {
  Frame,
  FrameDescription,
  FrameHeader,
  FrameFooter,
  FramePanel,
  FrameTitle,
} from "@/components/ui/frame"
import { Separator } from "@/components/ui/separator"
import { Slider } from "@/components/ui/slider"
import { WithTooltip } from "@/components/ui/tooltip"
import type { LoraPack, LoraStackEntry } from "@/lib/host"
import { pickableLoraPacks } from "@/lib/lora-packs"
import { LicenseLine } from "./license-info"

type LoraStackProps = {
  arch: string
  packs: LoraPack[]
  stack: LoraStackEntry[]
  onChange: (next: LoraStackEntry[]) => void
  onInstallVariant: (id: string, arch: RecipeArch) => void
  onOpenLibrary: () => void
  installingKey?: string | null
  queuedKeys?: string[]
  disabled?: boolean
  /** Stack entries this Blueprint leaves out (their pack doesn't run on it): named, never dropped silently. */
  skipped?: LoraStackEntry[]
  /**
   * Official helper LoRAs this Blueprint offers (Qwen Image Edit's Lightning): each one
   * not on the stack gets its own Add row here, since the LoRA picker lists only the
   * user's own packs.
   */
  helpers?: LoraPack[]
}

function formatStrength(n: number): string {
  const rounded = Math.round(n * 100) / 100
  if (Number.isInteger(rounded)) return String(rounded)
  return String(rounded)
}

/** Generate-panel stack: strength sliders and install for the current arch. */
export function LoraStack({
  arch,
  packs,
  stack,
  onChange,
  onInstallVariant,
  onOpenLibrary,
  installingKey,
  queuedKeys = [],
  disabled,
  skipped = [],
  helpers = [],
}: LoraStackProps) {
  // The user's own packs for this arch; the picker lists only these.
  const compatible = useMemo(
    () =>
      pickableLoraPacks(packs).filter(
        (p) => loraVariantFor(p.variants, arch) != null
      ),
    [packs, arch]
  )
  const offered = helpers.filter((h) => !stack.some((s) => s.id === h.id))

  function packFor(id: string) {
    return packs.find((p) => p.id === id)
  }

  /** The file this arch loads from the pack: its own variant, or its family's. */
  function variantFor(id: string) {
    const pack = packFor(id)
    return pack ? loraVariantFor(pack.variants, arch) : null
  }

  return (
    <Frame className="w-full bg-accent/70">
      <FrameHeader className="flex-row items-center justify-between gap-2 px-3 py-2.5">
        <FrameTitle>LoRAs</FrameTitle>
        <span className="font-mono text-xs text-muted-foreground tabular-nums">
          {stack.length}
        </span>
      </FrameHeader>

      {offered.length > 0 ? (
        <FramePanel className="bg-card p-0">
          {offered.map((helper, index) => (
            <Fragment key={helper.id}>
              {index > 0 ? <Separator /> : null}
              <div className="flex items-start gap-2 px-3 py-2.5">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium tracking-tight text-foreground">
                    {helper.name}
                  </p>
                  {helper.description ? (
                    <p className="mt-0.5 line-clamp-3 text-2xs text-muted-foreground">
                      {helper.description}
                    </p>
                  ) : null}
                  {/* An Official file: its license, as on every Official row. */}
                  <LicenseLine
                    className="mt-0.5"
                    license={loraVariantFor(helper.variants, arch)?.license}
                  />
                </div>
                <Button
                  type="button"
                  size="sm"
                  variant="secondary"
                  className="h-7 shrink-0 gap-1 rounded-md px-2 text-2xs"
                  disabled={disabled}
                  aria-label={`Add ${helper.name}`}
                  onClick={() =>
                    onChange([
                      ...stack,
                      { id: helper.id, strength: helper.defaultStrength ?? 1 },
                    ])
                  }
                >
                  <PlusIcon className="size-3.5" />
                  Add
                </Button>
              </div>
            </Fragment>
          ))}
        </FramePanel>
      ) : null}

      {stack.length === 0 ? (
        <FramePanel className="bg-card px-3 py-3">
          <FrameDescription className="text-xs">
            {compatible.length === 0
              ? "You haven't added a LoRA for this model family yet."
              : "Stack optional packs to steer style and detail."}
          </FrameDescription>
        </FramePanel>
      ) : (
        <FramePanel className="bg-card p-0">
          {stack.map((entry, index) => {
            const pack = packFor(entry.id)
            const variant = variantFor(entry.id)
            const ready = variant?.ready ?? false
            // Downloads are keyed by the variant's own arch (`sdxl` on Pony).
            const variantArch = variant?.arch ?? arch
            const min = pack?.strengthMin ?? 0
            const max = pack?.strengthMax ?? 2
            const step = max - min > 4 ? 0.1 : 0.05
            const busy = installingKey === `${entry.id}:${variantArch}`
            const queued =
              !busy && queuedKeys.includes(`${entry.id}:${variantArch}`)
            return (
              <Fragment key={entry.id}>
                {index > 0 ? <Separator /> : null}
                <div className="flex flex-col gap-1.5 px-3 py-2.5">
                  <div className="flex min-w-0 items-center gap-2">
                    <p className="min-w-0 flex-1 truncate text-sm font-medium tracking-tight text-foreground">
                      {pack?.name ?? entry.id}
                    </p>
                    {ready ? (
                      <span className="shrink-0 font-mono text-xs text-foreground tabular-nums">
                        {formatStrength(entry.strength)}
                      </span>
                    ) : (
                      <span className="shrink-0 text-3xs text-muted-foreground">
                        {busy
                          ? "Downloading…"
                          : queued
                            ? "Queued"
                            : "Needs download"}
                      </span>
                    )}
                    <WithTooltip label={`Remove ${pack?.name ?? entry.id}`}>
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        className="size-7 shrink-0 rounded-md p-0 text-muted-foreground hover:text-foreground"
                        disabled={disabled}
                        aria-label={`Remove ${pack?.name ?? entry.id}`}
                        onClick={() =>
                          onChange(stack.filter((s) => s.id !== entry.id))
                        }
                      >
                        <XIcon className="size-3.5" />
                      </Button>
                    </WithTooltip>
                  </div>

                  {!ready ? (
                    <Button
                      type="button"
                      size="sm"
                      variant="secondary"
                      className="mt-0.5 h-8 w-full rounded-lg text-2xs"
                      disabled={disabled || busy || queued}
                      onClick={() => {
                        if (!isRecipeArch(variantArch)) return
                        onInstallVariant(entry.id, variantArch)
                      }}
                    >
                      <DownloadIcon className="size-3.5" />
                      {busy ? "Downloading…" : queued ? "Queued" : "Install"}
                    </Button>
                  ) : (
                    <Slider
                      className="w-full min-w-0 [&_[data-slot=slider-control]]:min-h-4 [&_[data-slot=slider-control]]:min-w-0! [&_[data-slot=slider-control]]:items-center"
                      aria-label={`${pack?.name ?? entry.id} strength`}
                      min={min}
                      max={max}
                      step={step}
                      disabled={disabled}
                      value={[entry.strength]}
                      onValueChange={(value) => {
                        const next = Array.isArray(value) ? value[0] : value
                        if (typeof next !== "number") return
                        onChange(
                          stack.map((s) =>
                            s.id === entry.id ? { ...s, strength: next } : s
                          )
                        )
                      }}
                    />
                  )}
                </div>
              </Fragment>
            )
          })}
        </FramePanel>
      )}

      {skipped.length > 0 ? (
        <FramePanel className="bg-card px-3 py-2.5">
          <FrameDescription className="text-xs text-warning-foreground">
            Not used with {archLabel(arch)}:{" "}
            {skipped.map((s) => packFor(s.id)?.name ?? s.id).join(", ")}.{" "}
            {skipped.length === 1 ? "It isn't" : "They aren't"} made for this
            model.
          </FrameDescription>
        </FramePanel>
      ) : null}

      {/* Always there: with none of the user's own LoRAs yet, the picker says how to add one. */}
      <FrameFooter className="p-2">
        <Button
          type="button"
          size="sm"
          variant="secondary"
          className="h-8 w-full gap-1 rounded-lg text-2xs"
          disabled={disabled}
          onClick={onOpenLibrary}
        >
          <PlusIcon className="size-3.5" />
          Add LoRA
        </Button>
      </FrameFooter>
    </Frame>
  )
}
