"use client"

import { useState } from "react"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogClose,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogPanel,
  DialogPopup,
  DialogTitle,
} from "@/components/ui/dialog"
import {
  galleryImageSrc,
  type GalleryItem,
  type UpscaleModelInfo,
  type UpscaleRequest,
} from "@/lib/host"
import {
  buildUpscaleRequest,
  upscaleNotReadyReason,
  type UpscalePicks,
} from "@/lib/upscale-image"
import { restorerName } from "@/lib/blueprint-helpers"
import { deriveRefineState, restoreNote } from "./refine-derived"
import { RefineModelSelect } from "./refine-model-select"
import { RefineUsduControls } from "./refine-usdu-controls"

/** Upscale dialog props: the image, where its picks start, and the Refine install state. */
export type UpscaleImageDialogProps = {
  /** The gallery image to upscale; null closes the dialog. */
  item: GalleryItem | null
  onOpenChange: (open: boolean) => void
  /** Picks the dialog opens with (`initialUpscalePicks`). */
  initialPicks: UpscalePicks
  /** Why Ultimate SD Upscale can't refine this image; null when it can. */
  refineBlocked: string | null
  /** Arch of the Blueprint that made the image (turbo archs get a refine caution). */
  arch: string | null
  models: UpscaleModelInfo[]
  usduReady: boolean
  installingId: string | null
  queuedIds: string[]
  pendingIds: string[]
  onInstallModel: (id: string) => void
  onEnsureUsdu: () => void
  /** Queue the job; the caller closes the dialog. */
  onUpscale: (item: GalleryItem, request: UpscaleRequest) => void
}

type Size = { w: number; h: number }

/** The dialog's body for one image; remounted per image so its picks start fresh. */
function UpscaleForm({
  item,
  initialPicks,
  refineBlocked,
  arch,
  models,
  usduReady,
  installingId,
  queuedIds,
  pendingIds,
  onInstallModel,
  onEnsureUsdu,
  onUpscale,
}: Omit<UpscaleImageDialogProps, "item" | "onOpenChange"> & {
  item: GalleryItem
}) {
  const [picks, setPicks] = useState(initialPicks)
  // The file's own size (it may have been upscaled before), once the preview loads.
  const [size, setSize] = useState<Size | null>(null)
  const change = (patch: Partial<UpscalePicks>) =>
    setPicks((prev) => ({ ...prev, ...patch }))

  const canRefine = refineBlocked === null
  const usduEnabled = picks.usduEnabled && canRefine
  const derived = deriveRefineState({
    models,
    modelId: picks.modelId,
    usduEnabled,
    usduScale: picks.usduScale,
    width: size?.w,
    height: size?.h,
    arch,
    installingId,
    queuedIds,
    pendingIds,
  })
  const notReady = upscaleNotReadyReason(picks, models)
  const refines = usduEnabled && !derived.restorer

  return (
    <>
      <DialogHeader>
        <DialogTitle>Upscale image</DialogTitle>
        <DialogDescription>
          Makes a bigger copy of this image without generating it again. Turn on
          Ultimate SD Upscale to refine detail as it grows. The original stays
          in the gallery.
        </DialogDescription>
      </DialogHeader>
      <DialogPanel className="flex flex-col gap-3">
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img
          src={galleryImageSrc(item)}
          alt=""
          draggable={false}
          className="mx-auto max-h-40 rounded-lg object-contain"
          onLoad={(e) => {
            const im = e.currentTarget
            if (im.naturalWidth > 0 && im.naturalHeight > 0) {
              setSize({ w: im.naturalWidth, h: im.naturalHeight })
            }
          }}
        />
        <RefineModelSelect
          models={models}
          selected={derived.selected}
          installingId={installingId}
          queuedIds={queuedIds}
          pendingIds={pendingIds}
          modelInstalling={derived.modelInstalling}
          modelQueued={derived.modelQueued}
          modelBusy={derived.modelBusy}
          onModelIdChange={(id) => {
            const next = models.find((m) => m.id === id)
            // SUPIR and SeedVR2 refine by themselves: the USDU switch would do nothing.
            change(
              restorerName(next)
                ? { modelId: id, usduEnabled: false }
                : { modelId: id }
            )
          }}
          onInstallModel={onInstallModel}
          width={size?.w}
          height={size?.h}
          outW={derived.outW}
          outH={derived.outH}
          restorer={derived.restorer}
          usduEnabled={usduEnabled}
          effectiveScale={derived.effectiveScale}
        />
        {derived.restorer ? (
          <p className="text-3xs text-muted-foreground">
            {restoreNote(derived.restorer)}
          </p>
        ) : (
          <>
            <RefineUsduControls
              usduEnabled={usduEnabled}
              onUsduEnabledChange={(on) => change({ usduEnabled: on })}
              usduScale={picks.usduScale}
              onUsduScaleChange={(scale) => change({ usduScale: scale })}
              usduSteps={picks.usduSteps}
              onUsduStepsChange={(steps) => change({ usduSteps: steps })}
              usduDenoise={picks.usduDenoise}
              onUsduDenoiseChange={(denoise) =>
                change({ usduDenoise: denoise })
              }
              usduReady={usduReady}
              usduInstalling={derived.usduInstalling}
              usduQueued={derived.usduQueued}
              usduBusy={derived.usduBusy}
              turboArch={derived.turboArch}
              disabled={!canRefine}
              onEnsureUsdu={onEnsureUsdu}
            />
            {refineBlocked ? (
              <p className="text-xs text-muted-foreground">{refineBlocked}</p>
            ) : null}
          </>
        )}
        {notReady ? (
          <p className="text-xs text-muted-foreground" role="status">
            {notReady}
          </p>
        ) : null}
      </DialogPanel>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" />}>Cancel</DialogClose>
        <Button
          type="button"
          disabled={notReady !== null}
          onClick={() =>
            onUpscale(
              item,
              buildUpscaleRequest({ ...picks, usduEnabled }, models)
            )
          }
        >
          {refines ? "Upscale and refine" : "Upscale"}
        </Button>
      </DialogFooter>
    </>
  )
}

/**
 * Upscale (and optionally refine) an image already in the gallery, without
 * generating it again: pick the upscale model and Ultimate SD Upscale settings
 * (the same knobs as Refine), then queue the job. The result is a new image.
 */
export function UpscaleImageDialog({
  item,
  onOpenChange,
  ...form
}: UpscaleImageDialogProps) {
  // Keep showing the last image while the dialog animates closed, and start the
  // picks afresh each time it opens.
  const [prevItem, setPrevItem] = useState(item)
  const [shown, setShown] = useState(item)
  const [opens, setOpens] = useState(0)
  if (item !== prevItem) {
    setPrevItem(item)
    if (item) {
      setShown(item)
      setOpens((n) => n + 1)
    }
  }

  return (
    <Dialog open={item !== null} onOpenChange={onOpenChange}>
      <DialogPopup className="sm:max-w-md">
        {shown ? <UpscaleForm key={opens} item={shown} {...form} /> : null}
      </DialogPopup>
    </Dialog>
  )
}
