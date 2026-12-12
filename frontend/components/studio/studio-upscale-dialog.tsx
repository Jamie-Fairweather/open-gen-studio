"use client"

import { useShallow } from "zustand/react/shallow"
import { UpscaleImageDialog } from "@/components/workspace"
import {
  selectUpscaleInstallingId,
  selectUpscalePendingIds,
  selectUpscaleQueuedIds,
} from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { parseGalleryRecipe } from "@/lib/host"
import {
  initialUpscalePicks,
  refineBlockedReason,
  sourceBlueprint,
} from "@/lib/upscale-image"

/**
 * The Upscale dialog for the gallery image the store holds in `upscaleTarget`
 * (opened from a gallery tile or the image viewer). It starts from the Studio's
 * Refine picks and queues an Upscale job.
 */
export function StudioUpscaleDialog() {
  const s = useStudioStore(
    useShallow((s) => ({
      target: s.upscaleTarget,
      close: s.closeUpscaleDialog,
      upscale: s.handleUpscaleGalleryImage,
      blueprints: s.blueprints,
      models: s.upscaleModels,
      usduReady: s.usduReady,
      modelId: s.upscaleModelId,
      usduEnabled: s.usduEnabled,
      usduScale: s.usduScale,
      usduSteps: s.usduSteps,
      usduDenoise: s.usduDenoise,
      beginUpscaleInstall: s.beginUpscaleInstall,
      beginUsduInstall: s.beginUsduInstall,
    }))
  )
  const installingId = useStudioSelector(selectUpscaleInstallingId)
  const queuedIds = useStudioSelector(selectUpscaleQueuedIds)
  const pendingIds = useStudioSelector(selectUpscalePendingIds)

  const recipe = s.target ? parseGalleryRecipe(s.target) : null
  const refineBlocked = refineBlockedReason(recipe, s.blueprints)
  const arch = sourceBlueprint(recipe, s.blueprints)?.arch ?? null

  return (
    <UpscaleImageDialog
      item={s.target}
      onOpenChange={(open) => {
        if (!open) s.close()
      }}
      initialPicks={initialUpscalePicks(
        {
          modelId: s.modelId,
          usduEnabled: s.usduEnabled,
          usduScale: s.usduScale,
          usduSteps: s.usduSteps,
          usduDenoise: s.usduDenoise,
        },
        arch,
        refineBlocked !== null
      )}
      refineBlocked={refineBlocked}
      arch={arch}
      models={s.models}
      usduReady={s.usduReady}
      installingId={installingId}
      queuedIds={queuedIds}
      pendingIds={pendingIds}
      // The installs and the upscale each show their own failure.
      onInstallModel={(id) => s.beginUpscaleInstall(id).catch(() => {})}
      onEnsureUsdu={() => s.beginUsduInstall().catch(() => {})}
      onUpscale={(item, request) => s.upscale(item, request).catch(() => {})}
    />
  )
}
