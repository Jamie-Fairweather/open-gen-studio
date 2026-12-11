"use client"

import { useId } from "react"
import { SectionLabel } from "@/components/shell/section-label"
import {
  DEFAULT_RANGES,
  defaultFieldError,
  editedDefaultKeys,
  type DefaultRange,
} from "./recipe-form-helpers"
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
import {
  COMFY_SAMPLER_ITEMS,
  COMFY_SCHEDULER_ITEMS,
} from "@/lib/comfy-samplers"
import type { ArchDef, ArchId } from "@/lib/creator-arches"

const fieldLabel = "text-2xs font-medium text-muted-foreground"

/** The scheduler node an arch samples with in place of a named scheduler pick. */
const BUILT_IN_SCHEDULERS: Partial<Record<ArchId, string>> = {
  flux2: "Flux2Scheduler",
  ideogram4: "Ideogram4Scheduler",
  "ideogram4.6": "Ideogram4Scheduler",
}

/** Sampler, scheduler, steps, and CFG or guidance defaults for the chosen architecture. */
export type RecipeDefaultsSectionProps = {
  archId: ArchId
  arch: ArchDef
  sampler: string
  setSampler: (sampler: string) => void
  scheduler: string
  setScheduler: (scheduler: string) => void
  /** `null` while the field is empty. */
  steps: number | null
  setSteps: (steps: number | null) => void
  cfg: number | null
  setCfg: (cfg: number | null) => void
  guidance: number | null
  setGuidance: (guidance: number | null) => void
  allowNegative: boolean
  setAllowNegative: (allow: boolean) => void
}

/** Sampler/scheduler plus steps and CFG or guidance for the chosen arch. */
export function RecipeDefaultsSection({
  archId,
  arch,
  sampler,
  setSampler,
  scheduler,
  setScheduler,
  steps,
  setSteps,
  cfg,
  setCfg,
  guidance,
  setGuidance,
  allowNegative,
  setAllowNegative,
}: RecipeDefaultsSectionProps) {
  const shown = editedDefaultKeys(arch)
  const builtInScheduler = BUILT_IN_SCHEDULERS[archId]
  return (
    <section className="space-y-2.5 rounded-xl border border-border/50 bg-muted/10 p-4">
      <SectionLabel as="h2">Generate defaults</SectionLabel>
      <div
        className={
          builtInScheduler ? "grid gap-2.5" : "grid gap-2.5 sm:grid-cols-2"
        }
      >
        <div className="flex flex-col gap-1">
          <span className={fieldLabel}>Sampler</span>
          <Select
            items={COMFY_SAMPLER_ITEMS}
            value={COMFY_SAMPLER_ITEMS.find((i) => i.value === sampler) ?? null}
            onValueChange={(item) => {
              if (item) setSampler(item.value)
            }}
          >
            <SelectTrigger className="w-full">
              <SelectValue />
            </SelectTrigger>
            <SelectPopup alignItemWithTrigger={false}>
              {COMFY_SAMPLER_ITEMS.map((item) => (
                <SelectItem key={item.value} value={item}>
                  {item.label}
                </SelectItem>
              ))}
            </SelectPopup>
          </Select>
        </div>
        {builtInScheduler ? (
          <p className="text-2xs leading-snug text-muted-foreground">
            Scheduler: {builtInScheduler} (built-in)
          </p>
        ) : (
          <div className="flex flex-col gap-1">
            <span className={fieldLabel}>Scheduler</span>
            <Select
              items={COMFY_SCHEDULER_ITEMS}
              value={
                COMFY_SCHEDULER_ITEMS.find((i) => i.value === scheduler) ?? null
              }
              onValueChange={(item) => {
                if (item) setScheduler(item.value)
              }}
            >
              <SelectTrigger className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectPopup alignItemWithTrigger={false}>
                {COMFY_SCHEDULER_ITEMS.map((item) => (
                  <SelectItem key={item.value} value={item}>
                    {item.label}
                  </SelectItem>
                ))}
              </SelectPopup>
            </Select>
          </div>
        )}
      </div>

      <div className="grid grid-cols-2 gap-2">
        <DefaultNumberField
          range={DEFAULT_RANGES.steps}
          value={steps}
          onChange={setSteps}
        />
        {/* Same fields Save checks: Guidance, CFG, or neither (Flux.1 Schnell). */}
        {shown.includes("guidance") ? (
          <DefaultNumberField
            range={DEFAULT_RANGES.guidance}
            value={guidance}
            onChange={setGuidance}
          />
        ) : null}
        {shown.includes("cfg") ? (
          <DefaultNumberField
            range={DEFAULT_RANGES.cfg}
            value={cfg}
            onChange={setCfg}
          />
        ) : null}
      </div>
      {arch.capabilities.negative ? (
        <label className="flex items-center gap-2 text-xs">
          <input
            type="checkbox"
            checked={allowNegative}
            onChange={(e) => setAllowNegative(e.target.checked)}
            className="size-4 rounded border-input"
          />
          <span className="text-muted-foreground">
            Negative prompt when CFG &gt; 1
          </span>
        </label>
      ) : null}
    </section>
  )
}

/**
 * One Steps / CFG / Guidance field. Typed values clamp to the range on blur; an empty
 * or bad value stays visible, marked invalid with the reason, and Save refuses it.
 */
function DefaultNumberField({
  range,
  value,
  onChange,
}: {
  range: DefaultRange
  value: number | null
  onChange: (value: number | null) => void
}) {
  const errorId = useId()
  const error = defaultFieldError(range, value)
  return (
    <label className="flex min-w-0 flex-col gap-1">
      <span className={fieldLabel}>{range.label}</span>
      <NumberField
        size="sm"
        value={value}
        min={range.min}
        max={range.max}
        step={range.step}
        onValueChange={(v) => onChange(v)}
      >
        <NumberFieldGroup>
          <NumberFieldInput
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? errorId : undefined}
          />
        </NumberFieldGroup>
      </NumberField>
      {error ? (
        <span id={errorId} className="text-2xs text-destructive">
          {error}
        </span>
      ) : null}
    </label>
  )
}
