"use client"

import { ClipboardPasteIcon, ImagePlusIcon, XIcon } from "lucide-react"
import { useEffect, useRef, type ChangeEvent, type ClipboardEvent } from "react"
import { LicenseNote } from "@/components/catalog/license-info"
import { Button } from "@/components/ui/button"
import {
  Frame,
  FrameDescription,
  FrameHeader,
  FramePanel,
  FrameTitle,
} from "@/components/ui/frame"
import {
  Select,
  SelectItem,
  SelectPopup,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Slider } from "@/components/ui/slider"
import { ControlModelDownloads } from "@/components/workspace/control-model-downloads"
import {
  InstalledNode,
  type InstalledNodeProps,
} from "@/components/workspace/installed-node"
import { archLabel } from "@/lib/arch"
import type { ControlModelInfo } from "@/lib/host"
import { ACCEPTED_IMAGE_TYPES } from "@/lib/host/raw-image"
import {
  STYLE_REFERENCE_HINT,
  STYLE_REFERENCE_LABEL,
  STYLE_STRENGTH_MAX,
  STYLE_STRENGTH_MIN,
  STYLE_STRENGTH_STEP,
  formatStyleStrength,
  runsIpAdapter,
  styleModelsFor,
  styleReferenceArchList,
  styleReferenceOf,
  styleReferencesOf,
  type StyleReference,
} from "@/lib/style-reference"

/** Props of the Advanced rail's style reference frame. */
export type StyleReferenceControlsProps = {
  /** The active Blueprint's arch; null when none is loaded. */
  arch: string | null
  /** The picture as the webview loads it; null for none. */
  imageSrc: string | null
  strength: number
  onStrengthChange: (strength: number) => void
  /**
   * The way picked to run it; null (or one the arch doesn't run) is the arch's
   * first. Only an arch with more than one (Flux.1) shows the picker.
   */
  method?: StyleReference | null
  onMethodChange?: (method: StyleReference) => void
  /** A picked image file to take the look of (the store saves and checks it). */
  onFile: (file: File) => void
  /**
   * Take the look of the image on the clipboard (the store reads, saves and
   * checks it): the Paste button, and Ctrl+V while the frame has focus.
   */
  onPasteImage: () => void
  /** Take no picture's look again. */
  onClear: () => void
  /** The catalog's ControlNet and style models; null until they are listed. */
  catalog: ControlModelInfo[] | null
  /** Catalog ids downloading, queued or just clicked. */
  busyIds: string[]
  /** Download catalog row `id` (the style reference's models). */
  onInstallModel: (id: string) => void
  /** List the catalog's models (the first time the frame shows). */
  onLoadCatalog: () => void
  /**
   * The IP-Adapter node, with its Uninstall, while it is on disk; null when it
   * isn't. Shown only where the style runs IP-Adapter (not on core nodes).
   */
  ipAdapterNode?: InstalledNodeProps | null
  disabled?: boolean
}

/**
 * Advanced rail frame for a style reference: a picture whose look (colours,
 * light, brushwork) the next Generate takes, run by IP-Adapter on SD 1.5 and
 * SDXL, Flux Redux or USO on Flux.1, or Krea 2's style LoRA, with its models
 * one click away. A Blueprint whose arch takes none says so instead.
 */
export function StyleReferenceControls({
  arch,
  imageSrc,
  strength,
  onStrengthChange,
  method = null,
  onMethodChange,
  onFile,
  onPasteImage,
  onClear,
  catalog,
  busyIds,
  onInstallModel,
  onLoadCatalog,
  ipAdapterNode = null,
  disabled = false,
}: StyleReferenceControlsProps) {
  const fileRef = useRef<HTMLInputElement>(null)
  const style = styleReferenceOf(arch, method)
  const styleItems = styleReferencesOf(arch).map((value) => ({
    value,
    label: STYLE_REFERENCE_LABEL[value],
  }))
  const pick = () => fileRef.current?.click()

  // The catalog loads the first time a Blueprint that takes a style reference shows.
  const listed = catalog !== null
  useEffect(() => {
    if (style && !listed) onLoadCatalog()
  }, [style, listed, onLoadCatalog])

  const onFileChange = (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ""
    if (file) onFile(file)
  }

  // Ctrl+V while the frame has focus takes the clipboard's image, as Paste
  // does. Not from a dialog portalled out of it (React bubbles those here
  // too): an Uninstall confirm is not the style picture.
  const onPasteKey = (e: ClipboardEvent<HTMLDivElement>) => {
    if (disabled || !e.currentTarget.contains(e.target as Node)) return
    e.preventDefault()
    onPasteImage()
  }

  const pasteButton = (
    <Button
      type="button"
      size="sm"
      variant="secondary"
      className="flex-1"
      onClick={onPasteImage}
      disabled={disabled}
    >
      <ClipboardPasteIcon className="size-3.5" />
      Paste
    </Button>
  )

  const removeButton = (
    <Button
      type="button"
      size="sm"
      variant="ghost"
      className="flex-1"
      onClick={onClear}
    >
      <XIcon className="size-3.5" />
      Remove
    </Button>
  )

  if (!style) {
    return (
      <Frame className="w-full bg-accent/70">
        <FrameHeader className="px-3 py-2.5">
          <FrameTitle>Style reference</FrameTitle>
        </FrameHeader>
        <FramePanel className="bg-card px-3 py-3">
          <div className="flex flex-col gap-2">
            <FrameDescription className="text-xs">
              {arch
                ? `A style reference doesn't work with ${archLabel(arch)} models yet. Pick a ${styleReferenceArchList()} Blueprint to use one.`
                : "Pick a Blueprint to use a style reference."}
            </FrameDescription>
            {imageSrc ? <div className="flex">{removeButton}</div> : null}
          </div>
        </FramePanel>
      </Frame>
    )
  }

  const models = styleModelsFor(catalog, style)
  // The others run on core nodes: the IP-Adapter node is only IP-Adapter's to offer.
  const node = runsIpAdapter(style) ? ipAdapterNode : null
  const styleItem = styleItems.find((item) => item.value === style) ?? null
  return (
    <Frame className="w-full bg-accent/70" onPaste={onPasteKey}>
      <FrameHeader className="px-3 py-2.5">
        <FrameTitle>Style reference</FrameTitle>
      </FrameHeader>
      <FramePanel className="bg-card px-3 py-3">
        <input
          ref={fileRef}
          type="file"
          accept={ACCEPTED_IMAGE_TYPES.join(",")}
          className="sr-only"
          tabIndex={-1}
          aria-label="Style reference picture"
          onChange={onFileChange}
          disabled={disabled}
        />
        {!imageSrc ? (
          <div className="flex flex-col gap-2">
            <FrameDescription className="text-xs">
              Take the look of a picture: its colours, light and brushwork. What
              the image shows still comes from your prompt.
            </FrameDescription>
            <div className="flex gap-1.5">
              <Button
                type="button"
                size="sm"
                variant="secondary"
                className="flex-[2]"
                onClick={pick}
                disabled={disabled}
              >
                <ImagePlusIcon className="size-3.5" />
                Add a picture
              </Button>
              {pasteButton}
            </div>
          </div>
        ) : (
          <div className="flex flex-col gap-3">
            <div className="overflow-hidden rounded-lg border border-border/60 bg-muted/30">
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img
                src={imageSrc}
                alt="Take the look of this"
                className="mx-auto max-h-32 w-full object-contain"
              />
            </div>
            <div className="flex gap-1.5">
              <Button
                type="button"
                size="sm"
                variant="secondary"
                className="flex-1"
                onClick={pick}
                disabled={disabled}
              >
                <ImagePlusIcon className="size-3.5" />
                Change
              </Button>
              {pasteButton}
              {removeButton}
            </div>

            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between gap-2">
                <span className="text-3xs text-muted-foreground">Strength</span>
                <span className="font-mono text-xs text-foreground tabular-nums">
                  {formatStyleStrength(strength)}
                </span>
              </div>
              <Slider
                aria-label="Style strength"
                min={STYLE_STRENGTH_MIN}
                max={STYLE_STRENGTH_MAX}
                step={STYLE_STRENGTH_STEP}
                value={[strength]}
                onValueChange={(value) => {
                  const next = Array.isArray(value) ? value[0] : value
                  if (typeof next === "number") onStrengthChange(next)
                }}
              />
              <p className="text-3xs text-muted-foreground">
                Low leaves the prompt more room. High copies the picture&apos;s
                look closely.
              </p>
            </div>

            {styleItems.length > 1 ? (
              <div className="flex flex-col gap-1">
                <span className="text-3xs text-muted-foreground">Runs</span>
                <Select
                  items={styleItems}
                  value={styleItem}
                  onValueChange={(item) => {
                    if (item) onMethodChange?.(item.value)
                  }}
                >
                  <SelectTrigger
                    size="sm"
                    className="w-full"
                    aria-label="Style reference model"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectPopup alignItemWithTrigger={false}>
                    {styleItems.map((item) => (
                      <SelectItem key={item.value} value={item}>
                        {item.label}
                      </SelectItem>
                    ))}
                  </SelectPopup>
                </Select>
                <p className="text-3xs text-muted-foreground">
                  {STYLE_REFERENCE_HINT[style]}
                </p>
              </div>
            ) : null}

            <div className="flex flex-col gap-1">
              <p className="text-3xs text-muted-foreground">
                {catalog === null
                  ? "Looking for the style models…"
                  : models && !models.ready
                    ? `${STYLE_REFERENCE_LABEL[style]} needs its models before you Generate.`
                    : `Runs ${STYLE_REFERENCE_LABEL[style]}.`}
              </p>
              {/* Not installed: its Download row shows the license instead. */}
              {models?.ready ? <LicenseNote license={models.license} /> : null}
              {models ? (
                <ControlModelDownloads
                  models={[models]}
                  busyIds={busyIds}
                  onInstall={onInstallModel}
                  disabled={disabled}
                />
              ) : null}
            </div>
          </div>
        )}
        {node ? (
          <div className="mt-3 border-t border-border/60 pt-2">
            <InstalledNode {...node} disabled={disabled || node.disabled} />
          </div>
        ) : null}
      </FramePanel>
    </Frame>
  )
}
