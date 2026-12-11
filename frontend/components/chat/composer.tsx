"use client"

import {
  ArrowUpIcon,
  ClipboardPasteIcon,
  ImagesIcon,
  SquareIcon,
  UploadIcon,
  XIcon,
} from "lucide-react"
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ChangeEvent,
  type ClipboardEvent,
  type DragEvent,
  type KeyboardEvent,
} from "react"
import { pasteClipboardImage } from "@/components/studio/slices/paste-image"
import {
  selectOpenChatDraft,
  type ChatDraft,
} from "@/components/studio/slices/chat"
import { useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import { WithTooltip } from "@/components/ui/tooltip"
import {
  galleryDraftPicture,
  sameChatInput,
  uploadDraftPicture,
  type ChatComposerDraft,
  type ChatDraftPicture,
} from "@/lib/chat/session"
import {
  gallerySrc,
  galleryThumbSrc,
  isTauri,
  saveTempToolImage,
  type ChatImageInput,
  type GalleryItem,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { ACCEPTED_IMAGE_TYPES, imageFileProblem } from "@/lib/host/raw-image"
import { notifyError, notifyInfo } from "@/lib/notify"
import { THIN_SCROLLBAR } from "@/lib/thin-scrollbar"
import { cn } from "@/lib/utils"
import { ContinueFromNote } from "./continue-from-note"
import { ChatModelInstall, ChatModelPicker } from "./model-picker"

/** One toast for picture problems, so a new one replaces the last. */
const PICTURE_TOAST_ID = "chat-picture"
/** Title of a picture the composer can't take. */
const PICTURE_FAILED = "Can't use that picture"
/** Said in the browser preview, which can't save pictures. */
const DESKTOP_ONLY = "Adding a picture needs the desktop app."
/** Gallery pictures the picker shows. */
const GALLERY_SHOWN = 30

/** The URL that shows a picture waiting in the composer. */
function pictureSrc(picture: ChatDraftPicture): string {
  return gallerySrc(picture.path, picture.version)
}

/** `draft` with `picture` added at the end, unless it is there already. */
function withPicture(
  draft: ChatComposerDraft,
  picture: ChatDraftPicture
): ChatComposerDraft {
  return draft.pictures.some((p) => sameChatInput(p.input, picture.input))
    ? draft
    : { ...draft, pictures: [...draft.pictures, picture] }
}

/** `draft` without the picture `input`. */
function withoutPicture(
  draft: ChatComposerDraft,
  input: ChatImageInput
): ChatComposerDraft {
  const pictures = draft.pictures.filter((p) => !sameChatInput(p.input, input))
  return pictures.length === draft.pictures.length
    ? draft
    : { ...draft, pictures }
}

/** True when a drag carries files (not text or a link). */
function dragHasFiles(e: DragEvent): boolean {
  return Array.from(e.dataTransfer?.types ?? []).includes("Files")
}

/** True when a paste carries a picture and no text, so Ctrl+V adds the picture. */
function pasteHasImageOnly(e: ClipboardEvent): boolean {
  const data = e.clipboardData
  if (!data || data.getData("text/plain")) return false
  return Array.from(data.types ?? []).includes("Files")
}

/** Props for {@link Composer}. */
export type ComposerProps = {
  /** A turn is running in the thread on screen: Stop takes Send's place. */
  running: boolean
  /** Send `draft`; resolves to false when it wasn't sent, so the draft stays. */
  onSend: (draft: ChatDraft) => Promise<boolean>
  /** Stop the running turn. */
  onStop: () => void
}

/**
 * Where the user writes to Chat: words, plus pictures dropped on it, pasted (Ctrl+V or
 * Paste), uploaded or picked from the Gallery. Enter sends and Shift+Enter starts a new
 * line. While a turn runs, Stop ends it (the chat model thinking or a picture being made).
 * The Thinking switch is Chat's one setting for every thread; the host keeps it. Beside it,
 * the model picker ({@link ChatModelPicker}) shows and changes the chat's Blueprint; with
 * none installed that can edit, an Install card offers one. A picture's Edit pill puts
 * "Edit this picture: " in an empty composer and focuses it.
 *
 * Each thread keeps its own draft in the store (the words, the pictures and Continue from
 * here), so opening another thread, or restarting the app, brings it back.
 */
export function Composer({ running, onSend, onStop }: ComposerProps) {
  const gallery = useStudioStore((s) => s.gallery)
  const thinking = useStudioStore((s) => s.chatThinking)
  const changeChatThinking = useStudioStore((s) => s.changeChatThinking)
  const fill = useStudioStore((s) => s.chatComposerFill)
  const threadId = useStudioStore((s) => s.activeChatThreadId)
  const draft = useStudioStore(selectOpenChatDraft)
  const updateChatDraft = useStudioStore((s) => s.updateChatDraft)
  const { text, pictures } = draft
  const [sending, setSending] = useState(false)
  const [dropping, setDropping] = useState(false)
  const [pickerOpen, setPickerOpen] = useState(false)
  const fileRef = useRef<HTMLInputElement>(null)
  const textRef = useRef<HTMLTextAreaElement>(null)
  // A fill from before this composer mounted has been focused already.
  const focusedFill = useRef(fill)

  useEffect(() => {
    if (!fill || fill === focusedFill.current) return
    focusedFill.current = fill
    const el = textRef.current
    if (!el) return
    el.focus()
    el.setSelectionRange(el.value.length, el.value.length)
  }, [fill])
  const hintId = useId()
  const thinkingId = useId()
  const pickerId = useId()

  const canSend =
    !running && !sending && (text.trim() !== "" || pictures.length > 0)
  const galleryPictures = gallery
    .filter((item) => item.category === "image")
    .slice(0, GALLERY_SHOWN)

  /** Add the upload at `path` to thread `of`'s draft (the thread on screen when it began). */
  function addUpload(of: string | null, path: string) {
    updateChatDraft(of, (d) => withPicture(d, uploadDraftPicture(path)))
  }

  /** Save dropped or uploaded `files` as uploads and add them. Shows its own failures. */
  async function addFiles(files: File[]) {
    if (files.length === 0) return
    const of = threadId
    if (!isTauri()) {
      notifyInfo("Desktop app only", DESKTOP_ONLY, PICTURE_TOAST_ID)
      return
    }
    for (const file of files) {
      // HEIC, AVIF, a non-image or a huge file: say so now, not after the queue.
      const problem = imageFileProblem(file)
      if (problem) {
        notifyError(problem, PICTURE_FAILED, PICTURE_TOAST_ID)
        continue
      }
      try {
        addUpload(
          of,
          await saveTempToolImage(new Uint8Array(await file.arrayBuffer()))
        )
      } catch (e) {
        notifyHostError(e, PICTURE_FAILED, { id: PICTURE_TOAST_ID })
      }
    }
  }

  /** Add the picture on the clipboard. Shows its own failures. */
  async function paste() {
    const of = threadId
    const path = await pasteClipboardImage({
      title: PICTURE_FAILED,
      id: PICTURE_TOAST_ID,
      desktopOnly: DESKTOP_ONLY,
    })
    if (path) addUpload(of, path)
  }

  function togglePicked(item: GalleryItem) {
    const picture = galleryDraftPicture(item)
    updateChatDraft(threadId, (d) =>
      d.pictures.some((p) => sameChatInput(p.input, picture.input))
        ? withoutPicture(d, picture.input)
        : withPicture(d, picture)
    )
  }

  async function send() {
    if (!canSend) return
    const of = threadId
    setSending(true)
    try {
      const sent = await onSend({
        text: text.trim(),
        images: pictures.map((p) => p.input),
      })
      if (sent) {
        // Sent: the thread's draft starts again (Continue from here is the send's to drop).
        updateChatDraft(of, (d) => ({ ...d, text: "", pictures: [] }))
        setPickerOpen(false)
      }
    } finally {
      setSending(false)
    }
  }

  function onKeyDown(e: KeyboardEvent<HTMLTextAreaElement>) {
    if (e.nativeEvent.isComposing) return
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault()
      // send shows its own failure.
      send().catch(() => {})
    }
  }

  function onPaste(e: ClipboardEvent<HTMLTextAreaElement>) {
    if (!pasteHasImageOnly(e)) return
    e.preventDefault()
    // paste shows its own failure.
    paste().catch(() => {})
  }

  function onDragOver(e: DragEvent<HTMLDivElement>) {
    if (!dragHasFiles(e)) return
    e.preventDefault()
    e.dataTransfer.dropEffect = "copy"
    if (!dropping) setDropping(true)
  }

  function onDragLeave(e: DragEvent<HTMLDivElement>) {
    // Moving onto a child of the composer is not leaving it.
    if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
      setDropping(false)
    }
  }

  function onDrop(e: DragEvent<HTMLDivElement>) {
    if (!dragHasFiles(e)) return
    e.preventDefault()
    setDropping(false)
    // addFiles shows its own failures.
    addFiles(Array.from(e.dataTransfer.files ?? [])).catch(() => {})
  }

  function onFileChange(e: ChangeEvent<HTMLInputElement>) {
    const files = Array.from(e.target.files ?? [])
    e.target.value = ""
    // addFiles shows its own failures.
    addFiles(files).catch(() => {})
  }

  return (
    <div className="shrink-0 px-6 pt-2 pb-5">
      <p id={hintId} className="sr-only">
        Enter sends. Shift+Enter starts a new line.
      </p>
      <input
        ref={fileRef}
        type="file"
        accept={ACCEPTED_IMAGE_TYPES.join(",")}
        multiple
        aria-label="Upload pictures"
        className="sr-only"
        tabIndex={-1}
        onChange={onFileChange}
      />
      <div
        data-testid="chat-composer"
        className={cn(
          "relative mx-auto flex max-w-3xl flex-col overflow-hidden rounded-3xl border border-border bg-card shadow-lg transition-shadow has-[textarea:focus-visible]:border-ring has-[textarea:focus-visible]:ring-[3px] has-[textarea:focus-visible]:ring-ring/24",
          dropping && "border-dashed border-primary/70 ring-[3px] ring-ring/24"
        )}
        onDragEnter={onDragOver}
        onDragOver={onDragOver}
        onDragLeave={onDragLeave}
        onDrop={onDrop}
      >
        {dropping ? (
          <div
            role="status"
            className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center bg-background/70 px-4 text-center text-sm font-medium"
          >
            Drop to add this picture
          </div>
        ) : null}

        {pickerOpen ? (
          <div id={pickerId} className="border-b border-border p-2">
            {galleryPictures.length === 0 ? (
              <p className="p-2 text-sm text-muted-foreground">
                No pictures in the Gallery yet.
              </p>
            ) : (
              <ul
                aria-label="Gallery pictures"
                className="grid max-h-40 grid-cols-6 gap-1.5 overflow-y-auto sm:grid-cols-8"
              >
                {galleryPictures.map((item, i) => {
                  const picked = pictures.some((p) =>
                    sameChatInput(p.input, { kind: "gallery", id: item.id })
                  )
                  return (
                    <li key={item.id}>
                      <button
                        type="button"
                        aria-pressed={picked}
                        aria-label={`Gallery picture ${i + 1}`}
                        className={cn(
                          "aspect-square w-full overflow-hidden rounded-md bg-muted outline-none focus-visible:ring-2 focus-visible:ring-ring",
                          picked &&
                            "ring-2 ring-primary ring-offset-1 ring-offset-background"
                        )}
                        onClick={() => togglePicked(item)}
                      >
                        {/* eslint-disable-next-line @next/next/no-img-element -- a local library thumbnail */}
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
          </div>
        ) : null}

        <ChatModelInstall />

        <ContinueFromNote />

        {pictures.length > 0 ? (
          <ul
            aria-label="Pictures to send"
            className="flex flex-wrap gap-2 px-4 pt-3"
          >
            {pictures.map((p, i) => (
              <li
                key={p.input.kind === "gallery" ? p.input.id : p.input.path}
                className="relative size-16 overflow-hidden rounded-lg bg-muted"
              >
                {/* eslint-disable-next-line @next/next/no-img-element -- a local picture */}
                <img
                  src={pictureSrc(p)}
                  alt={`Attachment ${i + 1}`}
                  className="size-full object-cover"
                  // A picture a restart left in the draft may be gone (deleted from disk):
                  // it leaves the draft quietly, as it could never be sent.
                  onError={() =>
                    updateChatDraft(threadId, (d) => withoutPicture(d, p.input))
                  }
                />
                <button
                  type="button"
                  aria-label={`Remove picture ${i + 1}`}
                  className="absolute top-1 right-1 inline-flex size-6 items-center justify-center rounded-md border border-border/80 bg-background/90 text-foreground outline-none hover:bg-background focus-visible:ring-2 focus-visible:ring-ring"
                  onClick={() =>
                    updateChatDraft(threadId, (d) => withoutPicture(d, p.input))
                  }
                >
                  <XIcon className="size-3.5" />
                </button>
              </li>
            ))}
          </ul>
        ) : null}

        <textarea
          ref={textRef}
          aria-label="Message"
          aria-describedby={hintId}
          aria-keyshortcuts="Enter"
          value={text}
          onChange={(e) => {
            const value = e.target.value
            updateChatDraft(threadId, (d) => ({ ...d, text: value }))
          }}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
          placeholder="Ask for a picture, or say what to change."
          rows={1}
          className={cn(
            "field-sizing-content max-h-40 min-h-11 w-full resize-none overflow-y-auto bg-transparent px-4 pt-3.5 pb-2 text-base leading-relaxed text-foreground outline-none placeholder:text-muted-foreground/80",
            THIN_SCROLLBAR
          )}
        />

        <div className="flex items-center gap-1 px-2.5 pb-2.5">
          <WithTooltip label="Upload a picture">
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              aria-label="Upload a picture"
              onClick={() => fileRef.current?.click()}
            >
              <UploadIcon />
            </Button>
          </WithTooltip>
          <WithTooltip label="Paste a picture">
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              aria-label="Paste a picture"
              onClick={() => {
                // paste shows its own failure.
                paste().catch(() => {})
              }}
            >
              <ClipboardPasteIcon />
            </Button>
          </WithTooltip>
          <WithTooltip label="Pick from the Gallery">
            <Button
              type="button"
              size="icon-sm"
              variant={pickerOpen ? "secondary" : "ghost"}
              aria-label="Pick from the Gallery"
              aria-expanded={pickerOpen}
              aria-controls={pickerOpen ? pickerId : undefined}
              onClick={() => setPickerOpen((open) => !open)}
            >
              <ImagesIcon />
            </Button>
          </WithTooltip>

          <div className="ms-auto me-2 flex min-w-0 items-center gap-2">
            <ChatModelPicker running={running} />
            <span
              id={thinkingId}
              className="text-xs text-muted-foreground select-none"
            >
              Thinking
            </span>
            <Switch
              aria-labelledby={thinkingId}
              checked={thinking ?? true}
              disabled={thinking === null}
              onCheckedChange={(on) => {
                // changeChatThinking shows its own failure.
                changeChatThinking(on).catch(() => {})
              }}
            />
          </div>

          {running ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="rounded-full"
              onClick={onStop}
            >
              <SquareIcon className="fill-current" />
              Stop
            </Button>
          ) : (
            <Button
              type="button"
              size="sm"
              className="rounded-full"
              disabled={!canSend}
              onClick={() => {
                // send shows its own failure.
                send().catch(() => {})
              }}
            >
              <ArrowUpIcon />
              Send
            </Button>
          )}
        </div>
      </div>
    </div>
  )
}
