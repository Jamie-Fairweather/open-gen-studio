"use client"

import { ArrowUpRightIcon, CopyIcon, InfoIcon } from "lucide-react"
import { SectionLabel } from "@/components/shell/section-label"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import { WithTooltip } from "@/components/ui/tooltip"
import { copyText } from "@/lib/clipboard"
import {
  imageInfoRows,
  imageInfoText,
  type ImageInfo,
  type ImageSource,
} from "@/lib/image-info"
import { FromChatTag } from "./from-chat-tag"

type ImageInfoPanelProps = {
  info: ImageInfo
  /** The file's own pixel size, once loaded; shown when Refine made it bigger. */
  savedSize?: { w: number; h: number } | null
  /** Show gallery image `id` (the one this was made from). Omit to hide the link. */
  onShowSource?: (id: string) => void
}

function CopyButton({ what, text }: { what: string; text: string }) {
  return (
    <WithTooltip label={`Copy ${what}`}>
      <Button
        type="button"
        size="icon-xs"
        variant="ghost"
        className="size-7 shrink-0"
        aria-label={`Copy ${what}`}
        onClick={() => {
          // copyText shows its own failure.
          copyText(text).catch(() => {})
        }}
      >
        <CopyIcon className="size-3.5" />
      </Button>
    </WithTooltip>
  )
}

function PromptText({ label, text }: { label: string; text: string }) {
  return (
    <section className="min-w-0">
      <div className="mb-1 flex items-center justify-between gap-2">
        <SectionLabel mono as="h3">
          {label}
        </SectionLabel>
        <CopyButton what={label.toLowerCase()} text={text} />
      </div>
      <p className="text-sm leading-relaxed break-words whitespace-pre-wrap text-foreground/90 select-text">
        {text}
      </p>
    </section>
  )
}

/**
 * Shown on a chat Edit whose untouched areas were blended back from the original: Reuse
 * sends only the edit's own settings, so it makes the raw edit again, not this picture.
 */
function BlendedEditNote() {
  return (
    <p
      data-slot="blended-edit-note"
      className="flex gap-2 rounded-md border border-border/60 bg-muted/40 p-2.5 text-xs leading-relaxed text-muted-foreground"
    >
      <InfoIcon aria-hidden className="mt-0.5 size-3.5 shrink-0" />
      <span>
        The areas this edit left alone were blended back in from the original.
        Reuse rebuilds the raw edit, not this blended picture.
      </span>
    </p>
  )
}

/** How the "Made from" row names the way an image was made from its source. */
const MADE_BY_LABEL: Record<ImageSource["madeBy"], string> = {
  upscale: "Upscale",
  vary: "Vary",
  edit: "Edit",
  "remove-background": "Remove background",
}

/**
 * The "Made from" row: a link that shows the source image, and whether this image is an
 * Upscale, a Vary, an Edit or a Remove background of it.
 */
function SourceRow({
  source,
  onShow,
}: {
  source: ImageSource
  onShow: (id: string) => void
}) {
  const how = MADE_BY_LABEL[source.madeBy]
  return (
    <div className="contents">
      <dt className="text-muted-foreground">Made from</dt>
      <dd className="flex min-h-7 min-w-0 items-center gap-1.5">
        <Button
          type="button"
          size="xs"
          variant="link"
          className="-ms-2 underline"
          onClick={() => onShow(source.id)}
        >
          Source image
          <ArrowUpRightIcon className="size-3.5" />
        </Button>
        <span className="text-muted-foreground">by {how}</span>
      </dd>
    </div>
  )
}

/**
 * The image viewer's side panel: what made the image (prompt, negative, Blueprint,
 * size, seed, steps, CFG or guidance, sampler, LoRAs) with copy buttons, read from
 * the gallery recipe, and a link to the image it was upscaled or varied from. A chat
 * picture carries the "From chat" tag, and a blended chat Edit a note about Reuse.
 * Settings the image did not record are left out, not guessed.
 */
export function ImageInfoPanel({
  info,
  savedSize = null,
  onShowSource,
}: ImageInfoPanelProps) {
  const rows = imageInfoRows(info)
  const source = onShowSource ? info.source : null
  const upscaled =
    savedSize !== null &&
    info.width !== null &&
    info.height !== null &&
    (savedSize.w !== info.width || savedSize.h !== info.height)

  return (
    <aside
      aria-label="Image info"
      data-slot="image-info-panel"
      className="flex h-full w-80 max-w-[45vw] shrink-0 flex-col border-s border-border/60 bg-card/95 text-card-foreground shadow-lg backdrop-blur-md"
    >
      <div className="flex items-center justify-between gap-2 border-b border-border/60 py-2 ps-4 pe-2">
        <div className="flex min-w-0 items-center gap-2">
          <h2 className="text-sm font-medium tracking-tight">Image info</h2>
          {info.fromChat ? <FromChatTag /> : null}
        </div>
        <Button
          type="button"
          size="sm"
          variant="ghost"
          className="h-8 gap-1.5"
          onClick={() => {
            // copyText shows its own failure.
            copyText(imageInfoText(info)).catch(() => {})
          }}
        >
          <CopyIcon className="size-3.5" />
          Copy all
        </Button>
      </div>
      <ScrollArea className="min-h-0 flex-1" scrollFade>
        <div className="space-y-4 p-4">
          {info.prompt ? (
            <PromptText label="Prompt" text={info.prompt} />
          ) : (
            <p className="text-xs text-muted-foreground">No prompt recorded.</p>
          )}
          {info.negative ? (
            <PromptText label="Negative prompt" text={info.negative} />
          ) : null}
          {info.keepUntouchedApplied ? <BlendedEditNote /> : null}
          {rows.length > 0 || source ? (
            <dl className="grid grid-cols-[auto_minmax(0,1fr)] items-center gap-x-3 gap-y-1.5 text-xs">
              {rows.map((row) => (
                <div key={row.label} className="contents">
                  <dt className="text-muted-foreground">{row.label}</dt>
                  <dd className="flex min-h-7 min-w-0 items-center justify-between gap-1">
                    <span className="min-w-0 break-words text-foreground select-text">
                      {row.value}
                    </span>
                    {row.copy ? (
                      <CopyButton
                        what={row.label.toLowerCase()}
                        text={row.value}
                      />
                    ) : null}
                  </dd>
                </div>
              ))}
              {upscaled ? (
                <div className="contents">
                  <dt className="text-muted-foreground">Saved at</dt>
                  <dd className="flex min-h-7 items-center text-foreground">
                    {savedSize.w} × {savedSize.h} (refined)
                  </dd>
                </div>
              ) : null}
              {source && onShowSource ? (
                <SourceRow source={source} onShow={onShowSource} />
              ) : null}
            </dl>
          ) : (
            <p className="text-xs text-muted-foreground">
              No settings recorded for this image.
            </p>
          )}
        </div>
      </ScrollArea>
    </aside>
  )
}
