"use client"

import {
  ClipboardPasteIcon,
  FolderOpenIcon,
  ImagePlusIcon,
  RefreshCwIcon,
  XIcon,
} from "lucide-react"
import {
  useEffect,
  useId,
  useRef,
  type ChangeEvent,
  type ClipboardEvent,
} from "react"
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
import { Switch } from "@/components/ui/switch"
import { WithTooltip } from "@/components/ui/tooltip"
import { ControlModelDownloads } from "@/components/workspace/control-model-downloads"
import {
  InstalledNode,
  type InstalledNodeProps,
} from "@/components/workspace/installed-node"
import { archLabel } from "@/lib/arch"
import {
  CONTROLNET_MODELS_DIR,
  CONTROLNET_STRENGTH_MAX,
  CONTROLNET_STRENGTH_MIN,
  CONTROLNET_STRENGTH_STEP,
  CONTROL_TYPES,
  CONTROL_TYPE_INFO,
  canPreprocess,
  controlNetArchList,
  controlNetCatalogFor,
  controlNetChoices,
  controlNetFamily,
  controlNetModelsDir,
  formatControlStrength,
  suggestedControlNet,
  type ControlType,
} from "@/lib/controlnet"
import type { ControlModelInfo } from "@/lib/host"
import { ACCEPTED_IMAGE_TYPES } from "@/lib/host/raw-image"

/** The control-type picker's items, in the order Rust lists them. */
const TYPE_ITEMS = CONTROL_TYPES.map((value) => ({
  value,
  label: CONTROL_TYPE_INFO[value].label,
}))

/** Props of the Advanced rail's ControlNet frame. */
export type ControlNetControlsProps = {
  /** The active Blueprint's arch; null when none is loaded. */
  arch: string | null
  /** The control image as the webview loads it; null for none. */
  imageSrc: string | null
  controlType: ControlType
  onControlTypeChange: (type: ControlType) => void
  /** The image is a photo: make its depth map, pose or line art first. */
  preprocess: boolean
  onPreprocessChange: (preprocess: boolean) => void
  /** The catalog's ControlNet and style models; null until they are listed. */
  catalog: ControlModelInfo[] | null
  /** Catalog ids downloading, queued or just clicked. */
  busyIds: string[]
  /** Download catalog model `id`. */
  onInstallModel: (id: string) => void
  /** List the catalog's models (the first time the frame shows). */
  onLoadCatalog: () => void
  /** Picked model file name; empty when none is. */
  model: string
  /** Installed ControlNet model files; null until they are listed. */
  models: string[] | null
  /**
   * The models folder `models` was listed from; a list from another folder than
   * the arch's (`controlNetModelsDir`) is listed again. The shared `controlnet`
   * folder when not given.
   */
  modelsDir?: string | null
  onModelChange: (model: string) => void
  strength: number
  onStrengthChange: (strength: number) => void
  /** A picked image file to steer with (the store saves and checks it). */
  onFile: (file: File) => void
  /**
   * Steer with the image on the clipboard (the store reads, saves and checks
   * it): the Paste button, and Ctrl+V while the frame has focus.
   */
  onPasteImage: () => void
  /** Steer with no image again. */
  onClear: () => void
  /** List the installed models again (after adding a file to the folder). */
  onRefreshModels: () => void
  onOpenModelsFolder: () => void
  /**
   * The preprocessors ("Make it from a photo"), with their Uninstall, while they
   * are on disk; null when they aren't.
   */
  preprocessors?: InstalledNodeProps | null
  disabled?: boolean
}

/**
 * Advanced rail frame for ControlNet: a control image (edges, a depth map, a
 * pose, line art or the picture itself, or a photo to make one of those from)
 * that steers the layout of the next Generate, read by a ControlNet model from
 * the arch's ControlNet models folder, with the catalog's models for the
 * Blueprint's family one click away. A Blueprint whose arch takes no
 * ControlNet says so instead.
 */
export function ControlNetControls({
  arch,
  imageSrc,
  controlType,
  onControlTypeChange,
  preprocess,
  onPreprocessChange,
  catalog,
  busyIds,
  onInstallModel,
  onLoadCatalog,
  model,
  models,
  modelsDir = CONTROLNET_MODELS_DIR,
  onModelChange,
  strength,
  onStrengthChange,
  onFile,
  onPasteImage,
  onClear,
  onRefreshModels,
  onOpenModelsFolder,
  preprocessors = null,
  disabled = false,
}: ControlNetControlsProps) {
  const fileRef = useRef<HTMLInputElement>(null)
  const preprocessLabelId = useId()
  const family = controlNetFamily(arch)
  const dir = controlNetModelsDir(arch) ?? CONTROLNET_MODELS_DIR
  const pick = () => fileRef.current?.click()

  // The model list and the catalog load the first time a Blueprint that takes a
  // ControlNet shows, and the list again for one whose ControlNets are in
  // another folder (Z-Image's in `model_patches`).
  const listed = models !== null && modelsDir === dir
  const listedModels = listed ? models : null
  useEffect(() => {
    if (family && !listed) onRefreshModels()
  }, [family, listed, onRefreshModels])
  const catalogListed = catalog !== null
  useEffect(() => {
    if (family && !catalogListed) onLoadCatalog()
  }, [family, catalogListed, onLoadCatalog])

  const onFileChange = (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ""
    if (file) onFile(file)
  }

  // Ctrl+V while the frame has focus takes the clipboard's image, as Paste
  // does. Not from a dialog or picker portalled out of it (React bubbles those
  // here too): an Uninstall confirm is not the control image.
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

  if (!family) {
    return (
      <Frame className="w-full bg-accent/70">
        <FrameHeader className="px-3 py-2.5">
          <FrameTitle>ControlNet</FrameTitle>
        </FrameHeader>
        <FramePanel className="bg-card px-3 py-3">
          <div className="flex flex-col gap-2">
            <FrameDescription className="text-xs">
              {arch
                ? `ControlNet doesn't work with ${archLabel(arch)} models yet. Pick a ${controlNetArchList()} Blueprint to use one.`
                : "Pick a Blueprint to use ControlNet."}
            </FrameDescription>
            {imageSrc ? <div className="flex">{removeButton}</div> : null}
          </div>
        </FramePanel>
      </Frame>
    )
  }

  const typeItem = TYPE_ITEMS.find((item) => item.value === controlType) ?? null
  // This family's catalog files and the user's own (marked); never another
  // family's catalog files.
  const modelItems = controlNetChoices(listedModels ?? [], catalog, family).map(
    ({ name, yours }) => ({
      value: name,
      label: yours ? `${name} (Your file)` : name,
    })
  )
  const modelItem = modelItems.find((item) => item.value === model) ?? null
  // The catalog's ControlNets for this family, the one that reads this type first.
  const suggestion = suggestedControlNet(catalog ?? [], family, controlType)
  const downloads = [...controlNetCatalogFor(catalog ?? [], family)].sort(
    (a, b) => Number(b.id === suggestion?.id) - Number(a.id === suggestion?.id)
  )
  // The picked file's catalog row, for its license (a file the user added has none).
  const pickedRow = downloads.find((m) => m.ready && m.filename === model)

  return (
    <Frame className="w-full bg-accent/70" onPaste={onPasteKey}>
      <FrameHeader className="px-3 py-2.5">
        <FrameTitle>ControlNet</FrameTitle>
      </FrameHeader>
      <FramePanel className="bg-card px-3 py-3">
        <input
          ref={fileRef}
          type="file"
          accept={ACCEPTED_IMAGE_TYPES.join(",")}
          className="sr-only"
          tabIndex={-1}
          aria-label="Control image"
          onChange={onFileChange}
          disabled={disabled}
        />
        {!imageSrc ? (
          <div className="flex flex-col gap-2">
            <FrameDescription className="text-xs">
              Steer the layout with a control image: the edges of any picture, a
              depth map, a pose or line art.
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
                Add a control image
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
                alt="Steer with this"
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

            <div className="flex flex-col gap-1">
              <span className="text-3xs text-muted-foreground">
                The image shows
              </span>
              <Select
                items={TYPE_ITEMS}
                value={typeItem}
                onValueChange={(item) => {
                  if (item) onControlTypeChange(item.value)
                }}
              >
                <SelectTrigger
                  size="sm"
                  className="w-full"
                  aria-label="The image shows"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectPopup alignItemWithTrigger={false}>
                  {TYPE_ITEMS.map((item) => (
                    <SelectItem key={item.value} value={item}>
                      {item.label}
                    </SelectItem>
                  ))}
                </SelectPopup>
              </Select>
              <p className="text-3xs text-muted-foreground">
                {CONTROL_TYPE_INFO[controlType].hint}
              </p>
              {canPreprocess(controlType) ? (
                <div className="mt-1 flex items-start justify-between gap-2">
                  <div className="flex flex-col gap-0.5">
                    <span
                      id={preprocessLabelId}
                      className="text-xs text-foreground"
                    >
                      Make it from a photo
                    </span>
                    <span className="text-3xs text-muted-foreground">
                      {`The app works out the ${CONTROL_TYPE_INFO[controlType].label.toLowerCase()} first. The first time, it installs the tools for it (about 650 MB).`}
                    </span>
                  </div>
                  <Switch
                    checked={preprocess}
                    onCheckedChange={onPreprocessChange}
                    disabled={disabled}
                    aria-labelledby={preprocessLabelId}
                  />
                </div>
              ) : null}
            </div>

            <div className="flex flex-col gap-1">
              <div className="flex items-center justify-between gap-2">
                <span className="text-3xs text-muted-foreground">
                  ControlNet model
                </span>
                <div className="flex items-center gap-1">
                  <WithTooltip label="Look for new models">
                    <Button
                      type="button"
                      size="icon-xs"
                      variant="ghost"
                      aria-label="Look for new ControlNet models"
                      onClick={onRefreshModels}
                    >
                      <RefreshCwIcon className="size-3" />
                    </Button>
                  </WithTooltip>
                  <WithTooltip label="Open the models folder">
                    <Button
                      type="button"
                      size="icon-xs"
                      variant="ghost"
                      aria-label="Open the models folder"
                      onClick={onOpenModelsFolder}
                    >
                      <FolderOpenIcon className="size-3" />
                    </Button>
                  </WithTooltip>
                </div>
              </div>
              {modelItems.length > 0 ? (
                <Select
                  items={modelItems}
                  value={modelItem}
                  onValueChange={(item) => {
                    if (item) onModelChange(item.value)
                  }}
                >
                  <SelectTrigger
                    size="sm"
                    className="w-full"
                    aria-label="ControlNet model"
                  >
                    <SelectValue placeholder="Pick a model" />
                  </SelectTrigger>
                  <SelectPopup alignItemWithTrigger={false}>
                    {modelItems.map((item) => (
                      <SelectItem key={item.value} value={item}>
                        {item.label}
                      </SelectItem>
                    ))}
                  </SelectPopup>
                </Select>
              ) : null}
              <p className="text-3xs text-muted-foreground">
                {listedModels === null
                  ? "Looking for ControlNet models…"
                  : modelItems.length === 0
                    ? `No ControlNet models yet. Download one below, or put a ControlNet made for ${archLabel(family)} in the ${dir} folder of the models folder, then look again.`
                    : suggestion && !suggestion.ready
                      ? `Use one made for ${archLabel(family)}. ${suggestion.name} reads this kind of image: download it below.`
                      : `Use one made for ${archLabel(family)}.`}
              </p>
              <LicenseNote license={pickedRow?.license} />
              <ControlModelDownloads
                models={downloads}
                busyIds={busyIds}
                onInstall={onInstallModel}
                disabled={disabled}
              />
            </div>

            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between gap-2">
                <span className="text-3xs text-muted-foreground">Strength</span>
                <span className="font-mono text-xs text-foreground tabular-nums">
                  {formatControlStrength(strength)}
                </span>
              </div>
              <Slider
                aria-label="ControlNet strength"
                min={CONTROLNET_STRENGTH_MIN}
                max={CONTROLNET_STRENGTH_MAX}
                step={CONTROLNET_STRENGTH_STEP}
                value={[strength]}
                onValueChange={(value) => {
                  const next = Array.isArray(value) ? value[0] : value
                  if (typeof next === "number") onStrengthChange(next)
                }}
              />
              <p className="text-3xs text-muted-foreground">
                Low leaves the prompt more room. High follows the image closely.
              </p>
            </div>
          </div>
        )}
        {preprocessors ? (
          <div className="mt-3 border-t border-border/60 pt-2">
            <InstalledNode
              {...preprocessors}
              disabled={disabled || preprocessors.disabled}
            />
          </div>
        ) : null}
      </FramePanel>
    </Frame>
  )
}
