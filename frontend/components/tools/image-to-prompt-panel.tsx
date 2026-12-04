"use client"

import {
  ClipboardPasteIcon,
  ImageIcon,
  ImagesIcon,
  UploadIcon,
  XIcon,
} from "lucide-react"
import {
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type DragEvent,
} from "react"
import { useStudioStore } from "@/components/studio/store"
import { PromptToolPanel } from "@/components/tools/prompt-tool-panel"
import { ToolChipRow, ToolFieldLabel } from "@/components/tools/tool-shell"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Textarea } from "@/components/ui/textarea"
import {
  galleryItemCategory,
  gallerySrc,
  isTauri,
  pasteToolImage,
  saveTempToolImage,
  type GalleryItem,
} from "@/lib/host"
import { explainError } from "@/lib/explain-error"
import { ACCEPTED_IMAGE_TYPES, imageFileProblem } from "@/lib/host/raw-image"
import { PROMPT_FORMATS, STRUCTURED_FIELDS } from "@/lib/prompt-tools"
import { cn } from "@/lib/utils"

/** Gallery images the picker adds per "Show more". */
const GALLERY_PAGE = 24

function isImage(item: GalleryItem): boolean {
  return galleryItemCategory(item) === "image"
}

/**
 * Image-to-Prompt tool: take a reference (drop, paste, upload or gallery), caption it, edit
 * the output. The image can't change while a run is active. Writes to the studio only via
 * the bridge.
 */
export function ImageToPromptPanel() {
  const gallery = useStudioStore((s) => s.gallery)
  const galleryNext = useStudioStore((s) => s.galleryNext)
  const loadMoreGallery = useStudioStore((s) => s.loadMoreGallery)
  const consumeToolsHandoff = useStudioStore((s) => s.consumeToolsHandoff)
  const state = useStudioStore((s) => s.imageToPrompt)
  const patch = useStudioStore((s) => s.patchImageToPrompt)
  const setImage = useStudioStore((s) => s.setImageToPromptImage)
  const editField = useStudioStore((s) => s.editImageToPromptField)
  const fileRef = useRef<HTMLInputElement>(null)
  const [dragOver, setDragOver] = useState(false)
  const [shown, setShown] = useState(GALLERY_PAGE)
  const [loadingMore, setLoadingMore] = useState(false)

  const { imagePath, previewUrl, format, result, fields, busy, galleryOpen } =
    state

  useEffect(() => {
    const handoff = consumeToolsHandoff()
    // Refused (and left alone) while a run is active.
    if (handoff?.imagePath) setImage(handoff.imagePath)
    // An "auto" target is left as is: the run sends the active Blueprint's arch and the host
    // picks the target from it.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per visit
  }, [])

  const ingestFile = async (file: File) => {
    if (useStudioStore.getState().imageToPrompt.busy) return
    if (!isTauri()) {
      patch({ error: "Image upload requires the desktop app." })
      return
    }
    // HEIC, AVIF, BMP, a non-image or a huge file: say so now, not later in the queue.
    const problem = imageFileProblem(file)
    if (problem) {
      patch({ error: problem })
      return
    }
    try {
      const bytes = new Uint8Array(await file.arrayBuffer())
      setImage(await saveTempToolImage(bytes))
    } catch (e) {
      patch({ error: explainError(e, "Couldn't use this image").message })
    }
  }

  const pasteFromClipboard = async () => {
    if (!isTauri()) {
      patch({ error: "Pasting an image requires the desktop app." })
      return
    }
    try {
      const path = await pasteToolImage()
      if (path) setImage(path)
      else patch({ error: "No image on the clipboard. Copy an image first." })
    } catch (e) {
      patch({ error: explainError(e, "Couldn't paste the image").message })
    }
  }

  const onFileChange = (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ""
    if (file) void ingestFile(file)
  }

  const onDragOver = (e: DragEvent) => {
    e.preventDefault()
    // A run is reading the current image: show that a drop won't be taken.
    if (e.dataTransfer) e.dataTransfer.dropEffect = busy ? "none" : "copy"
    if (!dragOver) setDragOver(true)
  }

  const onDragLeave = (e: DragEvent) => {
    // Moving onto a child of the zone is not leaving it.
    if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
      setDragOver(false)
    }
  }

  const onDrop = (e: DragEvent) => {
    e.preventDefault()
    setDragOver(false)
    if (busy) return
    patch({ galleryOpen: false })
    const file = e.dataTransfer.files?.[0]
    if (file) void ingestFile(file)
  }

  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      if (useStudioStore.getState().imageToPrompt.busy) return
      const items = e.clipboardData?.items
      if (!items) return
      for (const item of items) {
        if (item.type.startsWith("image/")) {
          const file = item.getAsFile()
          if (file) {
            e.preventDefault()
            void ingestFile(file)
          }
          break
        }
      }
    }
    window.addEventListener("paste", onPaste)
    return () => window.removeEventListener("paste", onPaste)
    // eslint-disable-next-line react-hooks/exhaustive-deps -- mount-once paste listener
  }, [])

  const imageGallery = gallery.filter(isImage)
  const canShowMore = imageGallery.length > shown || galleryNext !== null

  const showMore = async () => {
    const want = shown + GALLERY_PAGE
    setShown(want)
    setLoadingMore(true)
    try {
      // Videos don't count: keep loading pages until there are enough images, or no more.
      while (
        useStudioStore.getState().gallery.filter(isImage).length < want &&
        useStudioStore.getState().galleryNext
      ) {
        if (!(await loadMoreGallery())) break
      }
    } finally {
      setLoadingMore(false)
    }
  }

  const pickGallery = (item: GalleryItem) => {
    patch({ galleryOpen: false })
    setImage(item.path)
  }

  const controls = (
    <>
      <input
        ref={fileRef}
        type="file"
        accept={ACCEPTED_IMAGE_TYPES.join(",")}
        className="sr-only"
        onChange={onFileChange}
        disabled={busy}
      />
      <div className="flex flex-col gap-2">
        <ToolFieldLabel>Source</ToolFieldLabel>
        <div
          data-testid="image-drop-zone"
          onDragEnter={onDragOver}
          onDragOver={onDragOver}
          onDragLeave={onDragLeave}
          onDrop={onDrop}
          className={cn(
            "relative overflow-hidden rounded-lg border bg-muted/20 transition-colors",
            dragOver
              ? busy
                ? "border-dashed border-destructive/60"
                : "border-dashed border-primary/70 bg-primary/10"
              : "border-border",
            previewUrl ? "aspect-[16/9]" : "min-h-40"
          )}
        >
          {previewUrl ? (
            <>
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img
                src={previewUrl}
                alt="Reference"
                className={cn(
                  "size-full object-contain transition-opacity",
                  dragOver && "opacity-40"
                )}
              />
              <button
                type="button"
                onClick={() => setImage(null)}
                disabled={busy}
                className="absolute top-2 right-2 inline-flex size-8 items-center justify-center rounded-md border border-border/80 bg-background/90 text-foreground backdrop-blur-sm transition-colors hover:bg-background focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none disabled:opacity-50"
                aria-label="Clear image"
              >
                <XIcon className="size-3.5" />
              </button>
            </>
          ) : (
            <div className="flex h-full min-h-40 flex-col items-center justify-center gap-2 px-4 text-center">
              <ImageIcon className="size-6 text-muted-foreground/80" />
              <p className="text-sm text-muted-foreground">
                Drop, paste, upload, or pick from gallery
              </p>
            </div>
          )}
          {dragOver ? (
            <div
              role="status"
              className="pointer-events-none absolute inset-0 flex items-center justify-center bg-background/60 px-4 text-center text-sm font-medium"
            >
              {busy
                ? "Wait for the run to finish to change the image"
                : "Drop to use this image"}
            </div>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-1.5">
          <Button
            type="button"
            size="sm"
            variant="secondary"
            className="min-h-9 gap-1.5"
            onClick={() => fileRef.current?.click()}
            disabled={busy}
          >
            <UploadIcon className="size-3.5" />
            Upload
          </Button>
          <Button
            type="button"
            size="sm"
            variant={galleryOpen ? "default" : "secondary"}
            className="min-h-9 gap-1.5"
            onClick={() => patch({ galleryOpen: !galleryOpen })}
            disabled={busy}
          >
            <ImagesIcon className="size-3.5" />
            Gallery
          </Button>
          <Button
            type="button"
            size="sm"
            variant="secondary"
            className="min-h-9 gap-1.5"
            disabled={busy}
            onClick={() => void pasteFromClipboard()}
          >
            <ClipboardPasteIcon className="size-3.5" />
            Paste
          </Button>
        </div>
      </div>

      {galleryOpen ? (
        <div className="h-40 rounded-lg border border-border">
          <ScrollArea className="h-full" scrollbarGutter>
            <div className="flex flex-col gap-1.5 p-1.5">
              {imageGallery.length === 0 && !galleryNext ? (
                <p className="p-2 text-sm text-muted-foreground">
                  No gallery images yet.
                </p>
              ) : (
                <ul className="grid grid-cols-4 gap-1.5 sm:grid-cols-5">
                  {imageGallery.slice(0, shown).map((item) => (
                    <li key={item.id}>
                      <button
                        type="button"
                        disabled={busy}
                        className="aspect-square w-full overflow-hidden rounded-md bg-muted outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
                        onClick={() => pickGallery(item)}
                      >
                        {/* eslint-disable-next-line @next/next/no-img-element */}
                        <img
                          src={gallerySrc(item.thumbnailPath || item.path)}
                          alt=""
                          className="size-full object-cover"
                        />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              {canShowMore ? (
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className="min-h-9 w-full"
                  disabled={loadingMore}
                  onClick={() => void showMore()}
                >
                  {loadingMore ? "Loading…" : "Show more"}
                </Button>
              ) : null}
            </div>
          </ScrollArea>
        </div>
      ) : null}

      <ToolChipRow
        label="Format"
        options={PROMPT_FORMATS}
        value={format}
        onChange={(v) => patch({ format: v })}
        disabled={busy}
      />
    </>
  )

  return (
    <PromptToolPanel
      tool="imageToPrompt"
      title="Image to Prompt"
      description="Caption a reference for your target model."
      providerId="qwenvl"
      runLabel="Generate"
      canRun={Boolean(imagePath)}
      resultTitle="Prompt"
      emptyText="Generated prompts appear here. Edit freely before sending to Image Studio."
      hasResult={Boolean(result.trim() || fields)}
      controls={controls}
    >
      {fields ? (
        <div className="flex flex-col gap-3">
          {STRUCTURED_FIELDS.map((key) => (
            <label key={key} className="flex flex-col gap-1.5">
              <ToolFieldLabel>{key}</ToolFieldLabel>
              <Textarea
                value={fields[key]}
                onChange={(e) => editField(key, e.target.value)}
                rows={2}
                className="min-h-16 resize-y"
              />
            </label>
          ))}
        </div>
      ) : (
        <Textarea
          value={result}
          onChange={(e) => patch({ result: e.target.value, fields: null })}
          placeholder={busy ? "Working…" : "Prompt output"}
          rows={10}
          className="min-h-48 resize-y"
        />
      )}
    </PromptToolPanel>
  )
}
