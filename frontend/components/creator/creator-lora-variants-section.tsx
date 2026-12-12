"use client"

import type { Dispatch, SetStateAction } from "react"
import { isCivitaiModelPage } from "./civitai-links"
import { newRow, type VariantRow } from "./creator-lora-helpers"
import { Button } from "@/components/ui/button"
import { SectionLabel } from "@/components/shell/section-label"
import { Input } from "@/components/ui/input"
import { RECIPE_ARCHES, archLabel, isRecipeArch } from "@/lib/arch"
import { PlusIcon, Trash2Icon, WandSparklesIcon } from "lucide-react"

/** Per-arch download URLs and the CivitAI fill action for a LoRA pack. */
export type CreatorLoraVariantsSectionProps = {
  variants: VariantRow[]
  setVariants: Dispatch<SetStateAction<VariantRow[]>>
  usedArches: Set<string>
  busy: boolean
  loadingEdit: boolean
  expanding: boolean
  updateVariant: (key: string, patch: Partial<VariantRow>) => void
  /** Fill empty rows from the CivitAI model page in row `key`. */
  fillFromCivitai: (key: string) => Promise<void>
}

/**
 * Per-arch download URLs and trigger words. A row holding a CivitAI model page gets a
 * Fill button that fills the other arches; nothing expands on paste or blur, so a pinned
 * version or a hand-typed link is never replaced. A row's trigger words replace the
 * pack's for that arch (each arch's file is often trained on its own word).
 */
export function CreatorLoraVariantsSection({
  variants,
  setVariants,
  usedArches,
  busy,
  loadingEdit,
  expanding,
  updateVariant,
  fillFromCivitai,
}: CreatorLoraVariantsSectionProps) {
  return (
    <section className="space-y-3">
      <div className="flex items-baseline justify-between gap-3">
        <SectionLabel>Model families</SectionLabel>
        <p className="text-2xs text-muted-foreground">
          Paste a CivitAI model page, then Fill to add every model family
        </p>
      </div>

      <div className="space-y-3">
        {variants.map((row, index) => (
          <div key={row.key} className="space-y-1.5">
            <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
              <select
                className="flex h-9 w-full shrink-0 rounded-lg border border-input bg-background px-3 text-sm sm:w-36"
                value={row.arch}
                disabled={loadingEdit || expanding}
                onChange={(e) =>
                  updateVariant(row.key, { arch: e.target.value })
                }
              >
                {RECIPE_ARCHES.map((a) => (
                  <option
                    key={a}
                    value={a}
                    disabled={usedArches.has(a) && a !== row.arch}
                  >
                    {archLabel(a)}
                  </option>
                ))}
                {!isRecipeArch(row.arch) ? (
                  <option value={row.arch}>{archLabel(row.arch)}</option>
                ) : null}
              </select>
              <Input
                placeholder={
                  index === 0 ? "CivitAI model / download URL" : "Download URL"
                }
                value={row.url}
                disabled={loadingEdit || expanding}
                onChange={(e) =>
                  updateVariant(row.key, { url: e.target.value })
                }
                className="min-w-0 flex-1 font-mono text-sm"
              />
              {isCivitaiModelPage(row.url) ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={busy || loadingEdit || expanding}
                  title="Add a download link for every model family this CivitAI model has. Rows that already have a link are kept."
                  onClick={() => {
                    // fillFromCivitai shows its own failure.
                    fillFromCivitai(row.key).catch(() => {})
                  }}
                >
                  <WandSparklesIcon className="size-3.5" />
                  {expanding ? "Filling…" : "Fill"}
                </Button>
              ) : null}
              {variants.length > 1 ? (
                <Button
                  type="button"
                  size="icon-sm"
                  variant="outline"
                  disabled={busy || loadingEdit || expanding}
                  aria-label="Remove model family"
                  onClick={() =>
                    setVariants((rows) => rows.filter((r) => r.key !== row.key))
                  }
                >
                  <Trash2Icon />
                </Button>
              ) : null}
            </div>
            {/* Lined up under the URL field (past the w-36 arch picker and its gap). */}
            <div className="sm:pl-38">
              <Input
                size="sm"
                placeholder="Trigger words for this model family only (optional)"
                aria-label={`${archLabel(row.arch)} trigger words`}
                title="Comma-separated. When set, these replace the pack's trigger words for this model family."
                value={row.triggerWords}
                disabled={loadingEdit || expanding}
                onChange={(e) =>
                  updateVariant(row.key, { triggerWords: e.target.value })
                }
                className="text-sm"
              />
            </div>
          </div>
        ))}
      </div>

      <Button
        type="button"
        size="sm"
        variant="outline"
        disabled={
          busy ||
          loadingEdit ||
          expanding ||
          (RECIPE_ARCHES.length > 0 && variants.length >= RECIPE_ARCHES.length)
        }
        onClick={() => {
          const nextArch =
            RECIPE_ARCHES.find((a) => !usedArches.has(a)) ??
            RECIPE_ARCHES[0] ??
            "krea2"
          setVariants((rows) => [...rows, newRow({ arch: nextArch })])
        }}
      >
        <PlusIcon className="size-3.5" />
        Add model family
      </Button>
    </section>
  )
}
