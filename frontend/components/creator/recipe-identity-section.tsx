"use client"

import { Input } from "@/components/ui/input"
import {
  Select,
  SelectItem,
  SelectPopup,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Textarea } from "@/components/ui/textarea"
import { WithTooltip } from "@/components/ui/tooltip"
import { CreatorIdSuggestion } from "./creator-id-suggestion"
import {
  CreatorThumbnailField,
  type PendingThumbnail,
} from "./creator-thumbnail-field"
import type { IdSuggestion } from "./pack-id"
import { ARCH_ITEMS, type ArchKey } from "@/lib/creator-arches"

const fieldLabel = "text-[11px] font-medium text-muted-foreground"
const sectionTitle =
  "text-[11px] font-semibold tracking-[0.08em] text-muted-foreground uppercase"

/** Blueprint name, id, architecture, description, and thumbnail — id is locked while editing. */
export type RecipeIdentitySectionProps = {
  editing: boolean
  busy: boolean
  loadingEdit: boolean
  /** Saved thumbnail to show; null once the user removed it (applies on Save). */
  thumbnailPath: string | null
  pendingThumb: PendingThumbnail | null
  /** Keep the picked image in the form; it is written on Save. */
  onPickThumbnail: (next: PendingThumbnail) => void
  /** Drop the image; a saved one is removed on Save. */
  onClearThumbnail: () => void
  name: string
  setName: (name: string) => void
  id: string
  setIdTouched: (touched: boolean) => void
  setIdManual: (id: string) => void
  /** Set after a save refused the id as taken: offers the suggested free id. */
  idSuggestion?: IdSuggestion | null
  /** Put the suggested free id in the Id field. */
  onUseSuggestedId?: () => void
  /** Architecture picker key: the arch id, or `flux:schnell` for a variant. */
  archId: ArchKey
  /** Pick another arch; the picker is disabled while loading or saving. */
  applyArch: (nextKey: ArchKey) => void
  /** When to pick the current arch (or another one), shown under the picker. */
  archHint?: string
  description: string
  setDescription: (description: string) => void
}

/** Blueprint name, id, architecture, and thumbnail — id is locked while editing. */
export function RecipeIdentitySection({
  editing,
  busy,
  loadingEdit,
  thumbnailPath,
  pendingThumb,
  onPickThumbnail,
  onClearThumbnail,
  name,
  setName,
  id,
  setIdTouched,
  setIdManual,
  idSuggestion = null,
  onUseSuggestedId,
  archId,
  applyArch,
  archHint,
  description,
  setDescription,
}: RecipeIdentitySectionProps) {
  return (
    <section className="space-y-2.5 rounded-xl border border-border/50 bg-muted/10 p-4">
      <h2 className={sectionTitle}>
        {editing ? "Edit blueprint" : "New blueprint"}
      </h2>
      <div className="space-y-1.5">
        <span className={fieldLabel}>Thumbnail</span>
        <CreatorThumbnailField
          savedPath={thumbnailPath}
          pending={pendingThumb}
          disabled={busy || loadingEdit}
          onPick={onPickThumbnail}
          onClear={onClearThumbnail}
        />
      </div>
      <div className="grid gap-2.5 sm:grid-cols-2">
        <label className="flex flex-col gap-1 sm:col-span-2">
          <span className={fieldLabel}>Name</span>
          <Input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="My realism pack"
          />
        </label>
        <div className="flex flex-col gap-1">
          <label className="flex flex-col gap-1">
            <span className={fieldLabel}>Id</span>
            <WithTooltip
              label={
                editing
                  ? "Id is fixed while editing. Save as a new blueprint to change it."
                  : undefined
              }
            >
              <Input
                value={id}
                onChange={(e) => {
                  setIdTouched(true)
                  setIdManual(e.target.value)
                }}
                placeholder="my-realism-pack"
                className="font-mono text-xs"
                disabled={editing || loadingEdit}
              />
            </WithTooltip>
          </label>
          {/* Outside the label, so the button is not part of the Id field's label. */}
          {idSuggestion && onUseSuggestedId ? (
            <CreatorIdSuggestion
              taken={idSuggestion.taken}
              suggestion={idSuggestion.suggestion}
              disabled={busy}
              onUse={onUseSuggestedId}
            />
          ) : null}
        </div>
        <div className="flex flex-col gap-1">
          <span className={fieldLabel}>Architecture</span>
          <Select
            items={ARCH_ITEMS}
            value={ARCH_ITEMS.find((i) => i.value === archId) ?? null}
            onValueChange={(item) => {
              if (item) applyArch(item.value)
            }}
            // A switch mid-load would be overwritten by the loaded pack; mid-save it
            // would change what is being written.
            disabled={busy || loadingEdit}
          >
            <SelectTrigger className="w-full">
              <SelectValue />
            </SelectTrigger>
            <SelectPopup alignItemWithTrigger={false}>
              {ARCH_ITEMS.map((item) => (
                <SelectItem key={item.value} value={item}>
                  {item.label}
                </SelectItem>
              ))}
            </SelectPopup>
          </Select>
          {archHint ? (
            <p className="text-[11px] leading-snug text-muted-foreground">
              {archHint}
            </p>
          ) : null}
        </div>
        <label className="flex flex-col gap-1 sm:col-span-2">
          <span className={fieldLabel}>Description</span>
          <Textarea
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            placeholder="Optional notes"
            rows={1}
            className="min-h-9 resize-none"
          />
        </label>
      </div>
    </section>
  )
}
