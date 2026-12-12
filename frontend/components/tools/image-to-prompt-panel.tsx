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
import { PromptToolsPanel } from "@/components/tools/prompt-tools-panel"
import { ToolChipRow, ToolFieldLabel } from "@/components/tools/tool-shell"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Textarea } from "@/components/ui/textarea"
import {
  gallerySrc,
  galleryThumbSrc,
  isTauri,
  pasteToolImage,
  saveTempToolImage,
  type GalleryItem,
} from "@/lib/host"
import { explainError } from "@/lib/explain-error"
import { ACCEPTED_IMAGE_TYPES, imageFileProblem } from "@/lib/host/raw-image"
import {
  IMAGE_SET_MODES,
  IMAGE_TO_PROMPT_MAX_IMAGES,
  PROMPT_FORMATS,
  STRUCTURED_FIELDS,
} from "@/lib/prompt-tools"
import { cn } from "@/lib/utils"

/** Gallery images the picker adds per "Show more". */
const GALLERY_PAGE = 24

/** What the panel says when there is no room for another image. */
const FULL = `Image to Prompt takes up to ${IMAGE_TO_PROMPT_MAX_IMAGES} images. Remove one to add another.`

function isImage(item: GalleryItem): boolean {
  return item.category === "image"
}

/** The images Image to Prompt has now (they may change while an upload is saved). */
function currentImages(): string[] {
  return useStudioStore.getState().imageToPrompt.imagePaths
}

/**
 * Image-to-Prompt tool: take up to `IMAGE_TO_PROMPT_MAX_IMAGES` references (drop, paste,
 * upload or gallery), caption them, edit the output. With more than one, a mode says what
 * to write from them. The images can't change while a run is active. Writes to the studio
 * only via the bridge.
 */
export function ImageToPromptPanel() {
  const gallery = useStudioStore((s) => s.gallery)
  const galleryNext = useStudioStore((s) => s.galleryPaging.image.next)
  const loadMoreGallery = useStudioStore((s) => s.loadMoreGallery)
  const consumeToolsHandoff = useStudioStore((s) => s.consumeToolsHandoff)
  const state = useStudioStore((s) => s.imageToPrompt)
  const patch = useStudioStore((s) => s.patchImageToPrompt)
  const setImage = useStudioStore((s) => s.setImageToPromptImage)
  const addImages = useStudioStore((s) => s.addImageToPromptImages)
  const removeImage = useStudioStore((s) => s.removeImageToPromptImage)
  const editField = useStudioStore((s) => s.editImageToPromptField)
  const fileRef = useRef<HTMLInputElement>(null)
  const [dragOver, setDragOver] = useState(false)
  const [shown, setShown] = useState(GALLERY_PAGE)
  const [loadingMore, setLoadingMore] = useState(false)

  const { imagePaths, imageMode, format, result, fields, busy, galleryOpen } =
    state
  const count = imagePaths.length
  const full = count >= IMAGE_TO_PROMPT_MAX_IMAGES
  const several = count > 1
  const modeHint = IMAGE_SET_MODES.find((m) => m.id === imageMode)?.hint
  // "What's different" writes a list, not a prompt: format and target don't apply.
  const listsDifferences = several && imageMode === "difference"

  useEffect(() => {
    const handoff = consumeToolsHandoff()
    // A picture sent from the Studio starts fresh with just that one. Refused (and left
    // alone) while a run is active.
    if (handoff?.imagePath) setImage(handoff.imagePath)
    // An "auto" target is left as is: the run sends the active Blueprint's arch and the host
    // picks the target from it.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per visit
  }, [])

  /**
   * Save dropped, pasted or picked `files` as uploads and add them, as many as there is
   * room for. Files that can't be used are skipped and the first reason is shown; so is
   * a save the host refused. Shows its own failures.
   */
  const ingestFiles = async (files: File[]) => {
    if (files.length === 0 || useStudioStore.getState().imageToPrompt.busy)
      return
    if (!isTauri()) {
      patch({ error: "Image upload requires the desktop app." })
      return
    }
    const room = IMAGE_TO_PROMPT_MAX_IMAGES - currentImages().length
    if (room <= 0) {
      patch({ error: FULL })
      return
    }
    // HEIC, AVIF, BMP, a non-image or a huge file: say so now, not later in the queue.
    const problems = files.map(imageFileProblem)
    const problem = problems.find(Boolean)
    const usable = files.filter((_, i) => !problems[i])
    const take = usable.slice(0, room)
    if (take.length === 0) {
      // Nothing to save: say why straight away.
      if (problem) patch({ error: problem })
      return
    }
    const saved = await Promise.allSettled(
      take.map(async (file) =>
        saveTempToolImage(new Uint8Array(await file.arrayBuffer()))
      )
    )
    const paths = saved.flatMap((s) =>
      s.status === "fulfilled" ? [s.value] : []
    )
    // Refused (the uploads let go) when a run started while they were saved.
    if (paths.length > 0) addImages(paths)
    if (useStudioStore.getState().imageToPrompt.busy) return
    const refused = saved.find((s) => s.status === "rejected")
    if (refused) {
      patch({
        error: explainError(refused.reason, "Couldn't use this image").message,
      })
    } else if (problem) {
      patch({ error: problem })
    } else if (usable.length > room) {
      patch({
        error: `Image to Prompt takes up to ${IMAGE_TO_PROMPT_MAX_IMAGES} images. The rest were left out.`,
      })
    }
  }

  const pasteFromClipboard = async () => {
    if (!isTauri()) {
      patch({ error: "Pasting an image requires the desktop app." })
      return
    }
    if (currentImages().length >= IMAGE_TO_PROMPT_MAX_IMAGES) {
      patch({ error: FULL })
      return
    }
    try {
      const path = await pasteToolImage()
      if (path) addImages([path])
      else patch({ error: "No image on the clipboard. Copy an image first." })
    } catch (e) {
      patch({ error: explainError(e, "Couldn't paste the image").message })
    }
  }

  const onFileChange = (e: ChangeEvent<HTMLInputElement>) => {
    const files = Array.from(e.target.files ?? [])
    e.target.value = ""
    // ingestFiles shows its own failures.
    ingestFiles(files).catch(() => {})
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
    // ingestFiles shows its own failures.
    ingestFiles(Array.from(e.dataTransfer.files ?? [])).catch(() => {})
  }

  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      if (useStudioStore.getState().imageToPrompt.busy) return
      const items = e.clipboardData?.items
      if (!items) return
      const files: File[] = []
      for (const item of items) {
        if (!item.type.startsWith("image/")) continue
        const file = item.getAsFile()
        if (file) files.push(file)
      }
      if (files.length === 0) return
      e.preventDefault()
      // ingestFiles shows its own failures.
      ingestFiles(files).catch(() => {})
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
        useStudioStore.getState().galleryPaging.image.next
      ) {
        if (!(await loadMoreGallery("image"))) break
      }
    } finally {
      setLoadingMore(false)
    }
  }

  /** A gallery tile adds its image, or takes it out again when it is already in. */
  const toggleGallery = (item: GalleryItem) => {
    if (imagePaths.includes(item.path)) removeImage(item.path)
    else addImages([item.path])
  }

  const removeButtonClass =
    "absolute top-1.5 right-1.5 inline-flex size-8 items-center justify-center rounded-md border border-border/80 bg-background/90 text-foreground backdrop-blur-sm transition-colors hover:bg-background focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none disabled:opacity-50"

  const dropMessage = busy
    ? "Wait for the run to finish to change the images"
    : full
      ? FULL
      : count === 0
        ? "Drop to use this image"
        : "Drop to add to these images"

  const controls = (
    <>
      <input
        ref={fileRef}
        type="file"
        accept={ACCEPTED_IMAGE_TYPES.join(",")}
        multiple
        aria-label="Upload images"
        className="sr-only"
        onChange={onFileChange}
        disabled={busy}
      />
      <div className="flex flex-col gap-2">
        <div className="flex items-baseline justify-between gap-2">
          <ToolFieldLabel>Source</ToolFieldLabel>
          {count > 0 ? (
            <span className="text-xs text-muted-foreground tabular-nums">
              {count} of {IMAGE_TO_PROMPT_MAX_IMAGES} images
            </span>
          ) : null}
        </div>
        <div
          data-testid="image-drop-zone"
          onDragEnter={onDragOver}
          onDragOver={onDragOver}
          onDragLeave={onDragLeave}
          onDrop={onDrop}
          className={cn(
            "relative overflow-hidden rounded-lg border bg-muted/20 transition-colors",
            dragOver
              ? busy || full
                ? "border-dashed border-destructive/60"
                : "border-dashed border-primary/70 bg-primary/10"
              : "border-border",
            count === 1 ? "aspect-[16/9]" : count === 0 && "min-h-40"
          )}
        >
          {count === 1 ? (
            <>
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img
                src={gallerySrc(imagePaths[0]!)}
                alt="Reference"
                className={cn(
                  "size-full object-contain transition-opacity",
                  dragOver && "opacity-40"
                )}
              />
              <button
                type="button"
                onClick={() => removeImage(imagePaths[0]!)}
                disabled={busy}
                className={removeButtonClass}
                aria-label="Remove image"
              >
                <XIcon className="size-3.5" />
              </button>
            </>
          ) : several ? (
            <ul
              aria-label="Images"
              className={cn(
                "grid grid-cols-3 gap-1.5 p-1.5 transition-opacity",
                dragOver && "opacity-40"
              )}
            >
              {imagePaths.map((path, i) => (
                <li
                  key={path}
                  className="relative aspect-square overflow-hidden rounded-md bg-muted"
                >
                  {/* eslint-disable-next-line @next/next/no-img-element */}
                  <img
                    src={gallerySrc(path)}
                    alt={`Reference ${i + 1}`}
                    className="size-full object-cover"
                  />
                  <span className="absolute bottom-1.5 left-1.5 rounded bg-background/90 px-1.5 text-xs font-medium tabular-nums">
                    {i + 1}
                  </span>
                  <button
                    type="button"
                    onClick={() => removeImage(path)}
                    disabled={busy}
                    className={removeButtonClass}
                    aria-label={`Remove image ${i + 1}`}
                  >
                    <XIcon className="size-3.5" />
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <div className="flex h-full min-h-40 flex-col items-center justify-center gap-2 px-4 text-center">
              <ImageIcon className="size-6 text-muted-foreground/80" />
              <p className="text-sm text-muted-foreground">
                Drop, paste, upload, or pick from gallery
              </p>
              <p className="text-xs text-muted-foreground">
                Up to {IMAGE_TO_PROMPT_MAX_IMAGES} images
              </p>
            </div>
          )}
          {dragOver ? (
            <div
              role="status"
              className="pointer-events-none absolute inset-0 flex items-center justify-center bg-background/60 px-4 text-center text-sm font-medium"
            >
              {dropMessage}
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
            disabled={busy || full}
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
            disabled={busy || full}
            onClick={() => {
              // The paste shows its own failure (error).
              pasteFromClipboard().catch(() => {})
            }}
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
                  {imageGallery.slice(0, shown).map((item, i) => {
                    const picked = imagePaths.includes(item.path)
                    return (
                      <li key={item.id}>
                        <button
                          type="button"
                          aria-pressed={picked}
                          aria-label={`Gallery image ${i + 1}`}
                          disabled={busy || (full && !picked)}
                          className={cn(
                            "aspect-square w-full overflow-hidden rounded-md bg-muted outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50",
                            picked &&
                              "ring-2 ring-primary ring-offset-1 ring-offset-background"
                          )}
                          onClick={() => toggleGallery(item)}
                        >
                          {/* eslint-disable-next-line @next/next/no-img-element */}
                          <img
                            src={galleryThumbSrc(item)}
                            alt=""
                            className="size-full object-cover"
                          />
                        </button>
                      </li>
                    )
                  })}
                </ul>
              )}
              {canShowMore ? (
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className="min-h-9 w-full"
                  disabled={loadingMore}
                  onClick={() => {
                    // A page that fails to load shows its own failure.
                    showMore().catch(() => {})
                  }}
                >
                  {loadingMore ? "Loading…" : "Show more"}
                </Button>
              ) : null}
            </div>
          </ScrollArea>
        </div>
      ) : null}

      {several ? (
        <div className="flex flex-col gap-1.5">
          <ToolChipRow
            label="With several images"
            options={IMAGE_SET_MODES}
            value={imageMode}
            onChange={(v) => patch({ imageMode: v })}
            disabled={busy}
          />
          {modeHint ? (
            <p className="text-xs text-muted-foreground">{modeHint}</p>
          ) : null}
        </div>
      ) : null}

      {/* A list of differences is plain text whatever the format, so no format applies. */}
      {listsDifferences ? null : (
        <ToolChipRow
          label="Format"
          options={PROMPT_FORMATS}
          value={format}
          onChange={(v) => patch({ format: v })}
          disabled={busy}
        />
      )}
    </>
  )

  return (
    <PromptToolsPanel
      tool="imageToPrompt"
      title="Image to Prompt"
      description="Caption a reference for your target model."
      runLabel="Generate"
      canRun={count > 0}
      showTarget={!listsDifferences}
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
    </PromptToolsPanel>
  )
}
