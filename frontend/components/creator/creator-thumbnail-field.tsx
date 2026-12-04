"use client"

import { ImageIcon, Trash2Icon, UploadIcon } from "lucide-react"
import { useRef, useState, type ChangeEvent } from "react"
import { Button } from "@/components/ui/button"
import { packThumbnailSrc } from "@/lib/host"
import { ACCEPTED_IMAGE_TYPES, imageFileProblem } from "@/lib/host/raw-image"
import { isTauri } from "@/lib/host/runtime"
import { notifyError } from "@/lib/notify"
import { cn } from "@/lib/utils"

/** Unsaved thumbnail bytes plus a blob URL for preview before the pack is written. */
export type PendingThumbnail = {
  /** The file as picked; the host judges its type (PNG, JPEG or WebP) from these bytes. */
  bytes: Uint8Array
  previewUrl: string
}

type CreatorThumbnailFieldProps = {
  /** Disk path preview when the pack already exists. */
  savedPath?: string | null
  pending?: PendingThumbnail | null
  disabled?: boolean
  onPick: (pending: PendingThumbnail) => void | Promise<void>
  onClear: () => void | Promise<void>
}

/** Pick or clear a PNG/JPEG/WebP thumbnail; desktop-only file bytes. */
export function CreatorThumbnailField({
  savedPath = null,
  pending = null,
  disabled = false,
  onPick,
  onClear,
}: CreatorThumbnailFieldProps) {
  const inputRef = useRef<HTMLInputElement>(null)
  const [busy, setBusy] = useState(false)
  const preview = pending?.previewUrl
    ? pending.previewUrl
    : savedPath
      ? packThumbnailSrc(savedPath)
      : null

  async function handleFile(file: File) {
    if (!isTauri()) {
      notifyError("Thumbnails require the desktop app", "Thumbnail")
      return
    }
    // Wrong type or too large: say so now, not when the pack is saved.
    const problem = imageFileProblem(file)
    if (problem) {
      notifyError(problem, "Thumbnail")
      return
    }
    setBusy(true)
    try {
      const bytes = new Uint8Array(await file.arrayBuffer())
      const previewUrl = URL.createObjectURL(file)
      await onPick({ bytes, previewUrl })
    } catch (e) {
      notifyError(e instanceof Error ? e.message : String(e), "Thumbnail")
    } finally {
      setBusy(false)
    }
  }

  function onChange(e: ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0]
    e.target.value = ""
    if (file) void handleFile(file)
  }

  return (
    <div className="space-y-2">
      <input
        ref={inputRef}
        type="file"
        accept={ACCEPTED_IMAGE_TYPES.join(",")}
        className="sr-only"
        disabled={disabled || busy}
        onChange={onChange}
      />
      <div
        className={cn(
          "relative overflow-hidden rounded-xl border border-border/60 bg-muted/20",
          "aspect-[4/3] max-w-xs"
        )}
      >
        {preview ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            key={preview}
            src={preview}
            alt=""
            className="absolute inset-0 size-full object-cover"
          />
        ) : (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-muted-foreground">
            <ImageIcon className="size-8 opacity-50" />
            <span className="text-xs">No thumbnail</span>
          </div>
        )}
      </div>
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="before:hidden"
          disabled={disabled || busy}
          onClick={() => inputRef.current?.click()}
        >
          <UploadIcon />
          {preview ? "Replace" : "Add thumbnail"}
        </Button>
        {preview ? (
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={disabled || busy}
            onClick={() => {
              void (async () => {
                setBusy(true)
                try {
                  await onClear()
                } catch (e) {
                  notifyError(
                    e instanceof Error ? e.message : String(e),
                    "Thumbnail"
                  )
                } finally {
                  setBusy(false)
                }
              })()
            }}
          >
            <Trash2Icon />
            Remove
          </Button>
        ) : null}
      </div>
    </div>
  )
}
