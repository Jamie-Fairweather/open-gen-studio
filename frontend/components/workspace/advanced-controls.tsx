"use client"

import type { RecipeArch } from "@/lib/arch"
import { DicesIcon, HistoryIcon } from "lucide-react"
import { useId, type Dispatch, type SetStateAction } from "react"
import { LoraStack } from "@/components/catalog"
import {
  ControlNetControls,
  type ControlNetControlsProps,
} from "./controlnet-controls"
import { RefineControls } from "./refine-controls"
import {
  StyleReferenceControls,
  type StyleReferenceControlsProps,
} from "./style-reference-controls"
import { Button } from "@/components/ui/button"
import {
  Frame,
  FrameHeader,
  FramePanel,
  FrameTitle,
} from "@/components/ui/frame"
import {
  NumberField,
  NumberFieldGroup,
  NumberFieldInput,
} from "@/components/ui/number-field"
import {
  Select,
  SelectItem,
  SelectPopup,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Slider } from "@/components/ui/slider"
import { WithTooltip } from "@/components/ui/tooltip"
import type {
  BlueprintControl,
  LoraPack,
  LoraStackEntry,
  UpscaleModelInfo,
} from "@/lib/host"
import { seedLockedNote } from "@/lib/blueprint-helpers"
import {
  COMFY_SAMPLER_ITEMS,
  COMFY_SCHEDULER_ITEMS,
  comfyChoiceLabel,
  type ComfyChoice,
} from "@/lib/comfy-samplers"
import { isNumberControl, normalizeControlNumber } from "@/lib/control-values"
import { notifySuccess } from "@/lib/notify"
import { cn } from "@/lib/utils"

/** Sampling controls drawn as sliders, in this order. */
const SAMPLING_SLIDER_IDS = ["steps", "cfg", "guidance"] as const

/**
 * Sampler and scheduler picks (`recipe::controls`, control type = id), with the
 * ComfyUI names the Studio lists, as the Creator does.
 */
const CHOICE_ITEMS: Record<string, readonly ComfyChoice[]> = {
  sampler: COMFY_SAMPLER_ITEMS,
  scheduler: COMFY_SCHEDULER_ITEMS,
}

/** Whether `control` is a sampler or scheduler pick. */
function isChoiceControl(control: BlueprintControl): boolean {
  return Object.hasOwn(CHOICE_ITEMS, control.type)
}

/**
 * The list for a pick, led by `value` when the list lacks it (a Blueprint's own
 * custom sampler), so the current choice always shows and stays selectable.
 */
function choiceItems(control: BlueprintControl, value: string): ComfyChoice[] {
  const items = CHOICE_ITEMS[control.type] ?? []
  return value && !items.some((item) => item.value === value)
    ? [{ value, label: comfyChoiceLabel(value) }, ...items]
    : [...items]
}

/** A control with its full slider range, all of it from Rust. */
type RangedControl = BlueprintControl & {
  min: number
  max: number
  step: number
}

/**
 * Whether `control` is a sampling slider. Its range must come whole from Rust
 * (`recipe::controls::number_range`, the same one that checks values before a run),
 * so the slider never offers a value the Blueprint refuses or hides its own default.
 * A control without one is shown as a plain number field.
 */
function isSamplingSlider(control: BlueprintControl): control is RangedControl {
  return (
    (SAMPLING_SLIDER_IDS as readonly string[]).includes(control.id) &&
    control.min != null &&
    control.max != null &&
    control.step != null
  )
}

/** Decimal places a step implies: 1 → 0, 0.1 → 1, 0.05 → 2. */
function stepDecimals(step: number): number {
  const text = String(step)
  const dot = text.indexOf(".")
  return dot === -1 ? 0 : text.length - dot - 1
}

type AdvancedControlsProps = {
  controls: BlueprintControl[]
  controlValues: Record<string, unknown>
  setControlValues: Dispatch<SetStateAction<Record<string, unknown>>>
  /** Seed of the selected gallery image (newest when none is selected); null disables "Use seed". */
  gallerySeed: number | null
  supportsLoras: boolean
  activeArch: string | null
  loraPacks: LoraPack[]
  loraStack: LoraStackEntry[]
  /** Stack entries this Blueprint leaves out; the LoRA panel names them. */
  skippedLoras?: LoraStackEntry[]
  /** Official helper LoRAs this Blueprint offers in its LoRA panel (e.g. Lightning). */
  helperLoras?: LoraPack[]
  onLoraStackChange: (stack: LoraStackEntry[]) => void
  loraInstallingKey: string | null
  loraQueuedKeys: string[]
  onOpenLoraLibrary: () => void
  onInstallLoraVariant: (id: string, arch: RecipeArch) => void
  showInstallHint: boolean
  showRefine: boolean
  upscaleEnabled: boolean
  onUpscaleEnabledChange: (enabled: boolean) => void
  upscaleModelId: string
  onUpscaleModelIdChange: (id: string) => void
  usduEnabled: boolean
  onUsduEnabledChange: (enabled: boolean) => void
  usduScale: 2 | 4
  onUsduScaleChange: (scale: 2 | 4) => void
  usduSteps: number
  onUsduStepsChange: (steps: number) => void
  usduDenoise: number
  onUsduDenoiseChange: (denoise: number) => void
  upscaleModels: UpscaleModelInfo[]
  usduReady: boolean
  upscaleInstallingId: string | null
  upscaleQueuedIds: string[]
  upscalePendingIds: string[]
  onInstallUpscaler: (id: string) => void
  onEnsureUsdu: () => void
  /** Uninstall Ultimate SD Upscale; shows its own outcome. */
  onUninstallUsdu?: () => Promise<void>
  refineWidth?: number
  refineHeight?: number
  /** The ControlNet frame's state and handlers; omitted: no ControlNet frame (not the Image tab). */
  controlNet?: ControlNetControlsProps
  /** The style reference frame's state and handlers; omitted: no style frame (not the Image tab). */
  styleReference?: StyleReferenceControlsProps
}

/**
 * Advanced rail body: sampling/seed, leftover blueprint controls, ControlNet, style reference, Refine, and
 * LoRA stack.
 * Everything stays editable while jobs run, wait or are paused: each job keeps the values
 * it was queued with.
 */
export function AdvancedControls({
  controls,
  controlValues,
  setControlValues,
  gallerySeed,
  supportsLoras,
  activeArch,
  loraPacks,
  loraStack,
  skippedLoras,
  helperLoras,
  onLoraStackChange,
  loraInstallingKey,
  loraQueuedKeys,
  onOpenLoraLibrary,
  onInstallLoraVariant,
  showInstallHint,
  showRefine,
  upscaleEnabled,
  onUpscaleEnabledChange,
  upscaleModelId,
  onUpscaleModelIdChange,
  usduEnabled,
  onUsduEnabledChange,
  usduScale,
  onUsduScaleChange,
  usduSteps,
  onUsduStepsChange,
  usduDenoise,
  onUsduDenoiseChange,
  upscaleModels,
  usduReady,
  upscaleInstallingId,
  upscaleQueuedIds,
  upscalePendingIds,
  onInstallUpscaler,
  onEnsureUsdu,
  onUninstallUsdu,
  refineWidth,
  refineHeight,
  controlNet,
  styleReference,
}: AdvancedControlsProps) {
  const idPrefix = useId()
  const seedControl = controls.find((c) => c.id === "seed")
  const sliderControls = SAMPLING_SLIDER_IDS.map((id) =>
    controls.find((c) => c.id === id)
  ).filter((c): c is RangedControl => c != null && isSamplingSlider(c))
  const choiceControls = controls.filter(isChoiceControl)
  const otherControls = controls.filter(
    (c) => c.id !== "seed" && !isSamplingSlider(c) && !isChoiceControl(c)
  )

  /** Store a number control's value, clamped to its range; junk or empty restores the default. */
  function setNumber(control: BlueprintControl, raw: unknown) {
    setControlValues((prev) => ({
      ...prev,
      [control.id]: normalizeControlNumber(control, raw),
    }))
  }

  function renderNumberControl(
    control: BlueprintControl,
    opts?: { stretch?: boolean; isSeed?: boolean }
  ) {
    const value = normalizeControlNumber(control, controlValues[control.id])
    const isSeed = opts?.isSeed ?? control.id === "seed"
    const inputId = `${idPrefix}-${control.id}`
    return (
      <div
        key={control.id}
        className={cn(
          "flex flex-col gap-1",
          opts?.stretch ? "w-full" : "min-w-[calc(50%-0.25rem)] flex-1"
        )}
      >
        {/* Labels only the input: wrapping the buttons too made a click on the caption press "Random seed". */}
        <label htmlFor={inputId} className="text-3xs text-muted-foreground">
          {isSeed ? "Seed (0 = random)" : control.label || control.id}
        </label>
        <div className="flex items-center gap-1.5">
          {isSeed ? (
            <WithTooltip label="Set to 0 (random each generate)">
              <Button
                type="button"
                size="icon-sm"
                variant="outline"
                className="size-8 shrink-0"
                aria-label="Random seed"
                onClick={() =>
                  setControlValues((prev) => ({
                    ...prev,
                    seed: 0,
                  }))
                }
              >
                <DicesIcon className="size-3.5" />
              </Button>
            </WithTooltip>
          ) : null}
          <NumberField
            id={inputId}
            size="sm"
            className="min-w-0 flex-1 gap-0"
            value={value}
            min={control.min ?? undefined}
            max={control.max ?? undefined}
            step={control.step ?? (control.integer ? 1 : "any")}
            format={{
              ...(isSeed ? { useGrouping: false } : {}),
              ...(control.integer ? { maximumFractionDigits: 0 } : {}),
            }}
            // A cleared field (null) restores the default; the text shows it on blur.
            onValueChange={(v) => setNumber(control, v)}
          >
            <NumberFieldGroup className="h-8">
              <NumberFieldInput
                className={cn(
                  "h-full! font-mono text-sm leading-none! font-medium tabular-nums sm:h-full!",
                  "text-center!"
                )}
              />
            </NumberFieldGroup>
          </NumberField>
          {isSeed ? (
            <WithTooltip label="Use seed from selected image">
              <Button
                type="button"
                size="icon-sm"
                variant="outline"
                className="size-8 shrink-0"
                aria-label="Use seed from selected image"
                disabled={gallerySeed == null}
                onClick={() => {
                  setControlValues((prev) => ({
                    ...prev,
                    seed: gallerySeed!,
                  }))
                  notifySuccess("Seed locked", seedLockedNote(gallerySeed!))
                }}
              >
                <HistoryIcon className="size-3.5" />
              </Button>
            </WithTooltip>
          ) : null}
        </div>
      </div>
    )
  }

  function renderSliderControl(control: RangedControl) {
    const { min, max, step } = control
    // Stored values are clamped to this same range, so the slider shows what is sent.
    const value = normalizeControlNumber(control, controlValues[control.id])
    const label = control.label || control.id
    const display = String(Number(value.toFixed(stepDecimals(step))))
    return (
      <div key={control.id} className="flex w-full flex-col gap-1.5">
        <div className="flex items-center justify-between gap-2">
          <span className="text-3xs text-muted-foreground">{label}</span>
          <span className="font-mono text-xs text-foreground tabular-nums">
            {display}
          </span>
        </div>
        <Slider
          className="w-full min-w-0 [&_[data-slot=slider-control]]:min-h-4 [&_[data-slot=slider-control]]:min-w-0! [&_[data-slot=slider-control]]:items-center"
          aria-label={label}
          min={min}
          max={max}
          step={step}
          value={[value]}
          onValueChange={(nextValue) => {
            const next = Array.isArray(nextValue) ? nextValue[0] : nextValue
            if (typeof next !== "number") return
            setNumber(control, next)
          }}
        />
      </div>
    )
  }

  function renderChoiceControl(control: BlueprintControl) {
    const stored = controlValues[control.id] ?? control.default
    const value = typeof stored === "string" ? stored : ""
    const items = choiceItems(control, value)
    const label = control.label || control.id
    return (
      <div key={control.id} className="flex w-full flex-col gap-1">
        <span className="text-3xs text-muted-foreground">{label}</span>
        <Select
          items={items}
          value={items.find((item) => item.value === value) ?? null}
          onValueChange={(item) => {
            if (!item) return
            setControlValues((prev) => ({ ...prev, [control.id]: item.value }))
          }}
        >
          <SelectTrigger size="sm" className="w-full" aria-label={label}>
            <SelectValue />
          </SelectTrigger>
          <SelectPopup alignItemWithTrigger={false}>
            {items.map((item) => (
              <SelectItem key={item.value} value={item}>
                {item.label}
              </SelectItem>
            ))}
          </SelectPopup>
        </Select>
      </div>
    )
  }

  return (
    <>
      {seedControl || sliderControls.length > 0 || choiceControls.length > 0 ? (
        <Frame className="w-full bg-accent/70">
          <FrameHeader className="px-3 py-2.5">
            <FrameTitle>Sampling</FrameTitle>
          </FrameHeader>
          <FramePanel className="bg-card p-3">
            <div className="flex flex-col gap-3">
              {seedControl
                ? renderNumberControl(seedControl, {
                    stretch: true,
                    isSeed: true,
                  })
                : null}
              {sliderControls.map((c) => renderSliderControl(c))}
              {choiceControls.map((c) => renderChoiceControl(c))}
            </div>
          </FramePanel>
        </Frame>
      ) : null}

      {otherControls.length > 0 ? (
        <Frame className="w-full bg-accent/70">
          <FrameHeader className="px-3 py-2.5">
            <FrameTitle>More</FrameTitle>
          </FrameHeader>
          <FramePanel className="bg-card p-3">
            <div className="flex flex-wrap gap-2">
              {otherControls.map((control) => {
                if (isNumberControl(control)) {
                  return renderNumberControl(control)
                }
                return (
                  <label
                    key={control.id}
                    className="flex w-full flex-col gap-1"
                  >
                    <span className="text-3xs text-muted-foreground">
                      {control.label || control.id}
                    </span>
                    <input
                      className="h-8 w-full rounded-lg border border-input bg-input/32 px-2.5 font-mono text-sm font-medium text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/24"
                      value={String(controlValues[control.id] ?? "")}
                      onChange={(e) =>
                        setControlValues((prev) => ({
                          ...prev,
                          [control.id]: e.target.value,
                        }))
                      }
                    />
                  </label>
                )
              })}
            </div>
          </FramePanel>
        </Frame>
      ) : null}

      {controlNet ? <ControlNetControls {...controlNet} /> : null}

      {styleReference ? <StyleReferenceControls {...styleReference} /> : null}

      {showRefine ? (
        <RefineControls
          enabled={upscaleEnabled}
          onEnabledChange={onUpscaleEnabledChange}
          modelId={upscaleModelId}
          onModelIdChange={onUpscaleModelIdChange}
          usduEnabled={usduEnabled}
          onUsduEnabledChange={onUsduEnabledChange}
          usduScale={usduScale}
          onUsduScaleChange={onUsduScaleChange}
          usduSteps={usduSteps}
          onUsduStepsChange={onUsduStepsChange}
          usduDenoise={usduDenoise}
          onUsduDenoiseChange={onUsduDenoiseChange}
          models={upscaleModels}
          usduReady={usduReady}
          installingId={upscaleInstallingId}
          queuedIds={upscaleQueuedIds}
          pendingIds={upscalePendingIds}
          onInstallModel={onInstallUpscaler}
          onEnsureUsdu={onEnsureUsdu}
          onUninstallUsdu={onUninstallUsdu}
          width={refineWidth}
          height={refineHeight}
          arch={activeArch}
        />
      ) : null}

      {supportsLoras && activeArch ? (
        <LoraStack
          arch={activeArch}
          packs={loraPacks}
          stack={loraStack}
          skipped={skippedLoras}
          helpers={helperLoras}
          onChange={onLoraStackChange}
          installingKey={loraInstallingKey}
          queuedKeys={loraQueuedKeys}
          onOpenLibrary={onOpenLoraLibrary}
          onInstallVariant={onInstallLoraVariant}
        />
      ) : null}

      {controls.length === 0 &&
      !supportsLoras &&
      !showRefine &&
      !controlNet &&
      !styleReference ? (
        <p className="text-xs text-muted-foreground">
          No advanced controls for this blueprint.
        </p>
      ) : null}

      {showInstallHint ? (
        <p className="text-xs text-warning-foreground">
          Models not installed yet. Open the blueprint picker to download.
        </p>
      ) : null}
    </>
  )
}
