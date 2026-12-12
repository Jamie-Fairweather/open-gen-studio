"use client"

import { SectionLabel } from "@/components/shell/section-label"
import { Input } from "@/components/ui/input"
import { WithTooltip } from "@/components/ui/tooltip"
import type { ModelDraft } from "./recipe-form-helpers"
import type { ArchDef } from "@/lib/creator-arches"

/** Per-slot download URLs and filename resolve for the chosen architecture. */
export type RecipeModelsSectionProps = {
  arch: ArchDef
  models: ModelDraft[]
  updateModelUrl: (index: number, url: string) => void
  resolveModelRow: (index: number, url: string) => Promise<void>
}

/** Per-slot download URLs; filename is derived (or resolved) from the URL. */
export function RecipeModelsSection({
  arch,
  models,
  updateModelUrl,
  resolveModelRow,
}: RecipeModelsSectionProps) {
  return (
    <section className="space-y-2.5 rounded-xl border border-border/50 bg-muted/10 p-4">
      <div className="flex items-baseline justify-between gap-3">
        <SectionLabel as="h2">Models</SectionLabel>
        <p className="text-2xs text-muted-foreground">Filename from URL</p>
      </div>
      {arch.modelsHint ? (
        <p className="text-2xs leading-snug text-muted-foreground">
          {arch.modelsHint}
        </p>
      ) : null}
      <div className="divide-y divide-border/50">
        {arch.slots.map((slot) => {
          const index = models.findIndex((m) => m.role === slot.role)
          const row = index >= 0 ? models[index] : null
          if (!row || index < 0) return null
          return (
            <div
              key={slot.role}
              className="grid gap-1.5 py-2.5 first:pt-0 last:pb-0"
            >
              <div className="flex items-baseline justify-between gap-2">
                <p className="text-xs font-medium">
                  {slot.label}
                  {slot.required ? (
                    <span className="text-destructive"> *</span>
                  ) : null}
                </p>
                <WithTooltip
                  label={`Saved in the ${slot.path} folder of your models folder`}
                >
                  <span className="font-mono text-3xs text-muted-foreground/80">
                    {slot.path}/
                  </span>
                </WithTooltip>
              </div>
              <div className="grid gap-1.5 sm:grid-cols-[minmax(0,1fr)_minmax(7.5rem,11rem)]">
                <Input
                  value={row.url}
                  onChange={(e) => updateModelUrl(index, e.target.value)}
                  onBlur={() => {
                    // resolveModelRow shows its own failure.
                    resolveModelRow(index, row.url).catch(() => {})
                  }}
                  placeholder="https://…/model.safetensors or CivitAI page"
                  className="font-mono text-xs"
                  required={slot.required}
                  aria-label={`${slot.label} download URL`}
                />
                <WithTooltip label={row.filename || "Filled from URL"}>
                  <Input
                    value={row.filename}
                    readOnly
                    tabIndex={-1}
                    placeholder="filename.safetensors"
                    className="border-transparent bg-transparent font-mono text-xs text-muted-foreground shadow-none read-only:opacity-100"
                    aria-label={`${slot.label} filename`}
                  />
                </WithTooltip>
              </div>
            </div>
          )
        })}
      </div>
    </section>
  )
}
