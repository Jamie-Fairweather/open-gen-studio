"use client"

import {
  CreatorThumbnailField,
  type PendingThumbnail,
} from "./creator-thumbnail-field"
import { Input } from "@/components/ui/input"

/** Props for the Creator LoRA identity fields (name, id, trigger words, thumbnail). */
export type CreatorLoraIdentitySectionProps = {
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
  triggerWords: string
  setTriggerWords: (text: string) => void
}

/** Pack name, id, trigger words and thumbnail — id is locked while editing. */
export function CreatorLoraIdentitySection({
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
  triggerWords,
  setTriggerWords,
}: CreatorLoraIdentitySectionProps) {
  return (
    <section className="space-y-3">
      <p className="text-[11px] font-medium tracking-[0.06em] text-muted-foreground uppercase">
        Pack
      </p>
      <div className="space-y-1.5">
        <span className="text-[11px] font-medium text-muted-foreground">
          Thumbnail
        </span>
        <CreatorThumbnailField
          savedPath={thumbnailPath}
          pending={pendingThumb}
          disabled={busy || loadingEdit}
          onPick={onPickThumbnail}
          onClear={onClearThumbnail}
        />
      </div>
      <Input
        placeholder="Name"
        value={name}
        disabled={loadingEdit}
        onChange={(e) => setName(e.target.value)}
      />
      <Input
        placeholder="Id"
        value={id}
        disabled={editing || loadingEdit}
        onChange={(e) => {
          setIdTouched(true)
          setIdManual(e.target.value)
        }}
        className="font-mono text-sm"
      />
      <Input
        placeholder="Trigger words, separated by commas (optional)"
        aria-label="Trigger words"
        value={triggerWords}
        disabled={loadingEdit}
        onChange={(e) => setTriggerWords(e.target.value)}
      />
    </section>
  )
}
