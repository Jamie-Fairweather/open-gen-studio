"use client"

import {
  ChevronLeftIcon,
  ChevronRightIcon,
  ImagesIcon,
  LayoutGridIcon,
  SlidersHorizontalIcon,
} from "lucide-react"
import { useEffect } from "react"
import {
  AdvancedControls,
  AdvancedPanel,
  FullscreenGallery,
  GalleryPanel,
  ImageLightbox,
  StudioPromptBar,
  VariationsGrid,
} from "@/components/workspace"
import { Button } from "@/components/ui/button"
import { SIDE_RAIL_WIDTH, SideRailHandle } from "@/components/shell"
import { MediaStage } from "@/components/studio/media-stage"
import { useAdvancedRailProps } from "@/components/studio/use-advanced-rail-props"
import { useFullscreenGallery } from "@/components/studio/use-fullscreen-gallery"
import {
  sharedGalleryView,
  useGalleryRailProps,
} from "@/components/studio/use-gallery-rail-props"
import { useMediaStageProps } from "@/components/studio/use-media-stage-props"
import { useRailsFitWindow } from "@/components/studio/use-rails-fit-window"
import { StudioGenerationStatus } from "@/components/studio/generation-status"
import { isRecipeArch } from "@/lib/arch"
import { isInstalled, restorerName } from "@/lib/blueprint-helpers"
import { galleryImageSrc, gallerySrc, parseGalleryRecipe } from "@/lib/host"
import { closeAfterHandOff } from "@/lib/gallery-hand-off"
import { imageInfo } from "@/lib/image-info"
import type { GalleryViewProps } from "@/components/workspace/gallery-panel"
import type { InstalledNodeProps } from "@/components/workspace/installed-node"

/** What each first-use custom node's Uninstall confirm says. */
const NODE_UNINSTALL_DESCRIPTION: Record<string, string> = {
  controlnet_aux:
    "This deletes the preprocessors and their weights (about 650 MB) from ComfyUI. The next Generate that makes a control image from a photo installs them again.",
  ipadapter:
    "This deletes the IP-Adapter node from ComfyUI. Its models stay. The next Generate with a style reference installs it again.",
}

/** Stage, prompt bar, and side rails for a media route. The tab comes from the store, which reads it from the pathname. */
export function MediaWorkspace() {
  useRailsFitWindow()
  const stage = useMediaStageProps()
  const {
    studioTab,
    selected,
    advanced,
    controlNet,
    styleReference,
    controlModelBusyIds,
    advancedControls,
    gallerySeed,
    supportsLoras,
    activeArch,
    activeLoraStack,
    skippedLoraStack,
    helperLoras,
    loraInstallingKey,
    loraQueuedKeys,
    upscaleInstallingId,
    upscaleQueuedIds,
    upscalePendingIds,
  } = useAdvancedRailProps()
  const rail = useGalleryRailProps()
  const { gallery, imageActions } = rail
  // The gallery image on stage; a live frame is not one yet (no info, nothing to reuse).
  const stageItem = stage.showLiveStage ? null : stage.previewItem
  const stageRecipe = stageItem ? parseGalleryRecipe(stageItem) : null
  const imageTab = studioTab === "image"
  // Edit with no Blueprint that can: the Blueprint picker installs one.
  const openBlueprintPicker = () => gallery.setPickerOpen(true)
  const fullscreen = useFullscreenGallery(stage.showGalleryRail)

  // What both gallery views (the rail and the full-screen gallery) show and do: the
  // same store bindings, so their filters and the image on stage match. The rail opens
  // the stage's viewer; the full-screen gallery has its own over its grid.
  const galleryView: GalleryViewProps = {
    ...sharedGalleryView(rail, `${stage.studioLabel} Gallery`),
    onUpscale: imageTab ? gallery.onUpscale : undefined,
    onRemoveBackground: imageTab ? gallery.onRemoveBackground : undefined,
    onVary: imageTab ? gallery.onVary : undefined,
    onEdit: imageTab ? gallery.onEdit : undefined,
    onInpaint: imageTab ? gallery.onInpaint : undefined,
    onUseAsControl: imageTab ? gallery.onUseAsControl : undefined,
    showLive: stage.showLiveGhost,
    livePreviewSrc: stage.livePreviewSrc ?? stage.pendingPreviewSrc,
    followLive: stage.followLive,
    onSelectLive: () => {
      if (stage.followLive) {
        gallery.selectItem(gallery.selectedId)
      } else {
        stage.enterFollowLive()
      }
    },
  }

  // The viewer's actions that hand the image to the studio. Opened from the
  // full-screen gallery, they close it too, so the result is in view.
  const viewerHandOffs = closeAfterHandOff(
    {
      onImageToPrompt: stageItem
        ? () => gallery.openImageToPrompt({ imagePath: stageItem.path })
        : undefined,
      onVary:
        stageItem && imageTab ? () => gallery.onVary(stageItem) : undefined,
      onEdit:
        stageItem && imageTab
          ? (blueprintId?: string) => gallery.onEdit(stageItem, blueprintId)
          : undefined,
      onInstallEditBlueprint: openBlueprintPicker,
      onUseAsControl:
        stageItem && imageTab
          ? () => gallery.onUseAsControl(stageItem)
          : undefined,
      onInpaint:
        stageItem && imageTab ? () => gallery.onInpaint(stageItem) : undefined,
      onReusePrompt:
        stageItem && stageRecipe?.prompt
          ? () => gallery.onReusePrompt(stageItem)
          : undefined,
      onReuseSettings:
        stageItem && stageRecipe
          ? () => gallery.onReuseSettings(stageItem)
          : undefined,
    },
    () => fullscreen.setOpen(false)
  )

  // The ControlNet and style panels offer Uninstall for the nodes they installed:
  // list them once (they reload on `custom-nodes://updated`).
  const customNodesListed = controlNet.customNodes !== null
  const loadCustomNodes = controlNet.loadCustomNodes
  useEffect(() => {
    // The load shows its own failure.
    if (studioTab === "image" && !customNodesListed)
      loadCustomNodes().catch(() => {})
  }, [studioTab, customNodesListed, loadCustomNodes])
  /** Custom node `id`'s Uninstall line, while it is on disk. */
  const installedNode = (id: string): InstalledNodeProps | null => {
    const node = controlNet.customNodes?.find((n) => n.id === id)
    if (!node?.installed) return null
    return {
      name: node.name,
      description: NODE_UNINSTALL_DESCRIPTION[id] ?? "",
      onUninstall: () => controlNet.beginCustomNodeUninstall(id),
    }
  }

  return (
    <>
      <div
        className="absolute inset-0 flex flex-col transition-[left,right] duration-300 ease-out motion-reduce:transition-none"
        style={{
          left: stage.stageInsetLeft,
          right: stage.stageInsetRight,
        }}
      >
        <main className="relative flex min-h-0 flex-1 items-center justify-center px-5 py-4 md:px-10">
          {stage.showVariationsGrid ? (
            <VariationsGrid
              slots={stage.batchSlots}
              selectedId={stage.selectedGalleryId}
              livePreviewSrc={stage.livePreviewSrc ?? stage.pendingPreviewSrc}
              srcFor={galleryImageSrc}
              tileWidth={stage.stageDims.width}
              tileHeight={stage.stageDims.height}
              onSelectImage={stage.showVariation}
              onSelectLive={stage.showLiveVariation}
            />
          ) : (
            <MediaStage
              showLiveStage={stage.showLiveStage}
              livePreviewSrc={stage.livePreviewSrc}
              pendingPreviewSrc={stage.pendingPreviewSrc}
              previewSrc={
                stage.previewItem ? galleryImageSrc(stage.previewItem) : null
              }
              stageWidth={stage.stageDims.width}
              stageHeight={stage.stageDims.height}
              studioLabel={stage.studioLabel}
              dimStill={stage.waitingForFirstFrame}
              canGenerate={stage.canGenerate}
              onUseExample={stage.applyExamplePrompt}
              onOpenLightbox={() => stage.setLightboxOpen(true)}
              onPromotePending={stage.promotePendingPreview}
            />
          )}
          {stage.batchSlots.length > 0 ? (
            <Button
              type="button"
              size="sm"
              variant={stage.showVariationsGrid ? "default" : "secondary"}
              className="absolute top-4 right-4 z-20 rounded-full"
              aria-pressed={stage.showVariationsGrid}
              aria-label={`Variations grid (${stage.batchSlots.length} images)`}
              onClick={stage.toggleVariationsGrid}
            >
              <LayoutGridIcon className="size-3.5" />
              <span className="tabular-nums">{stage.batchSlots.length}</span>
            </Button>
          ) : null}
          <StudioGenerationStatus />
        </main>

        <StudioPromptBar />
      </div>

      {stage.showAdvancedRail ? (
        <>
          <SideRailHandle
            side="left"
            open={advanced.open}
            offset={SIDE_RAIL_WIDTH}
            count={activeLoraStack.length}
            icon={<SlidersHorizontalIcon className="size-3.5 opacity-90" />}
            onClick={() => advanced.setOpen(!advanced.open)}
            aria-label={advanced.open ? "Close advanced" : "Open advanced"}
            tooltip={advanced.open ? "Close advanced" : "Open advanced"}
          >
            {advanced.open ? (
              <ChevronLeftIcon className="size-4 opacity-70" />
            ) : (
              <ChevronRightIcon className="size-4 opacity-70" />
            )}
          </SideRailHandle>

          <AdvancedPanel open={advanced.open}>
            <AdvancedControls
              controls={advancedControls}
              controlValues={advanced.controlValues}
              setControlValues={advanced.setControlValues}
              gallerySeed={gallerySeed}
              supportsLoras={supportsLoras}
              activeArch={activeArch}
              loraPacks={advanced.loraPacks}
              loraStack={activeLoraStack}
              skippedLoras={skippedLoraStack}
              helperLoras={helperLoras}
              onLoraStackChange={advanced.setLoraStack}
              loraInstallingKey={loraInstallingKey}
              loraQueuedKeys={loraQueuedKeys}
              onOpenLoraLibrary={() => advanced.setLoraPickerOpen(true)}
              onInstallLoraVariant={(id, arch) => {
                if (!isRecipeArch(arch)) return
                // The begin…Install actions show their own failures.
                advanced.beginLoraInstall(id, arch).catch(() => {})
              }}
              showInstallHint={Boolean(selected && !isInstalled(selected))}
              showRefine={studioTab === "image"}
              upscaleEnabled={advanced.upscaleEnabled}
              onUpscaleEnabledChange={advanced.setUpscaleEnabled}
              upscaleModelId={advanced.upscaleModelId}
              onUpscaleModelIdChange={(id) => {
                advanced.setUpscaleModelId(id)
                const next = advanced.upscaleModels.find((m) => m.id === id)
                if (restorerName(next)) advanced.setUsduEnabled(false)
              }}
              usduEnabled={advanced.usduEnabled}
              onUsduEnabledChange={advanced.setUsduEnabled}
              usduScale={advanced.usduScale}
              onUsduScaleChange={advanced.setUsduScale}
              usduSteps={advanced.usduSteps}
              onUsduStepsChange={advanced.setUsduSteps}
              usduDenoise={advanced.usduDenoise}
              onUsduDenoiseChange={advanced.setUsduDenoise}
              upscaleModels={advanced.upscaleModels}
              usduReady={advanced.usduReady}
              upscaleInstallingId={upscaleInstallingId}
              upscaleQueuedIds={upscaleQueuedIds}
              upscalePendingIds={upscalePendingIds}
              onInstallUpscaler={(id) => {
                advanced.beginUpscaleInstall(id).catch(() => {})
              }}
              onEnsureUsdu={() => {
                advanced.beginUsduInstall().catch(() => {})
              }}
              onUninstallUsdu={advanced.beginUsduUninstall}
              refineWidth={
                Number(advanced.controlValues.width) || stage.stageDims.width
              }
              refineHeight={
                Number(advanced.controlValues.height) || stage.stageDims.height
              }
              // Only images take a control image for now.
              controlNet={
                studioTab === "image"
                  ? {
                      arch: activeArch,
                      imageSrc: controlNet.controlImage
                        ? gallerySrc(
                            controlNet.controlImage.path,
                            controlNet.controlImage.sourceId
                          )
                        : null,
                      controlType: controlNet.controlType,
                      onControlTypeChange: controlNet.setControlType,
                      preprocess: controlNet.controlPreprocess,
                      onPreprocessChange: controlNet.setControlPreprocess,
                      catalog: controlNet.controlModelsCatalog,
                      busyIds: controlModelBusyIds,
                      onInstallModel: (id) => {
                        // The install shows its own failure.
                        controlNet.beginControlModelInstall(id).catch(() => {})
                      },
                      // The store's own function: stable, so the first-load effect runs once.
                      onLoadCatalog: controlNet.loadControlModels,
                      model: controlNet.controlModel,
                      models: controlNet.controlNetModels,
                      modelsDir: controlNet.controlNetModelsDir,
                      onModelChange: controlNet.setControlModel,
                      strength: controlNet.controlStrength,
                      onStrengthChange: controlNet.setControlStrength,
                      onFile: (file) => {
                        // The upload shows its own failure.
                        controlNet.handleControlImageFile(file).catch(() => {})
                      },
                      onPasteImage: () => {
                        // The paste shows its own failure.
                        controlNet.handleControlImagePaste().catch(() => {})
                      },
                      onClear: () => controlNet.setControlImage(null),
                      // The store's own function: stable, so the frame's first-load effect runs once.
                      onRefreshModels: controlNet.loadControlNetModels,
                      onOpenModelsFolder: () => {
                        // Opening the folder shows its own failure.
                        controlNet.openControlNetModelsFolder().catch(() => {})
                      },
                      preprocessors: installedNode("controlnet_aux"),
                    }
                  : undefined
              }
              styleReference={
                studioTab === "image"
                  ? {
                      arch: activeArch,
                      imageSrc: styleReference.styleImage
                        ? gallerySrc(
                            styleReference.styleImage.path,
                            styleReference.styleImage.sourceId
                          )
                        : null,
                      strength: styleReference.styleStrength,
                      onStrengthChange: styleReference.setStyleStrength,
                      method: styleReference.styleMethod,
                      onMethodChange: styleReference.setStyleMethod,
                      onFile: (file) => {
                        // The upload shows its own failure.
                        styleReference
                          .handleStyleImageFile(file)
                          .catch(() => {})
                      },
                      onPasteImage: () => {
                        // The paste shows its own failure.
                        styleReference.handleStyleImagePaste().catch(() => {})
                      },
                      onClear: () => styleReference.setStyleImage(null),
                      catalog: controlNet.controlModelsCatalog,
                      busyIds: controlModelBusyIds,
                      onInstallModel: (id) => {
                        // The install shows its own failure.
                        controlNet.beginControlModelInstall(id).catch(() => {})
                      },
                      onLoadCatalog: controlNet.loadControlModels,
                      ipAdapterNode: installedNode("ipadapter"),
                    }
                  : undefined
              }
            />
          </AdvancedPanel>
        </>
      ) : null}

      {stage.showGalleryRail ? (
        <>
          <FullscreenGallery
            {...galleryView}
            open={fullscreen.open}
            onOpenChange={fullscreen.setOpen}
            tileSize={fullscreen.tileSize}
            onTileSizeChange={fullscreen.setTileSize}
            viewerInfo={(item) => {
              const recipe = parseGalleryRecipe(item)
              return recipe ? imageInfo(recipe, advanced.loraPacks) : null
            }}
          />
          <SideRailHandle
            side="right"
            open={gallery.open}
            offset={SIDE_RAIL_WIDTH}
            count={gallery.total}
            icon={<ImagesIcon className="size-3.5 opacity-90" />}
            onClick={() => gallery.setOpen(!gallery.open)}
            aria-label={gallery.open ? "Close gallery" : "Open gallery"}
            tooltip={gallery.open ? "Close gallery" : "Open gallery"}
          >
            {gallery.open ? (
              <ChevronRightIcon className="size-4 opacity-70" />
            ) : (
              <ChevronLeftIcon className="size-4 opacity-70" />
            )}
          </SideRailHandle>

          <GalleryPanel
            {...galleryView}
            open={gallery.open}
            onOpenViewer={() => stage.setLightboxOpen(true)}
            onOpenFullscreen={() => fullscreen.setOpen(true)}
          />
        </>
      ) : null}

      {stage.stageSrc ? (
        <ImageLightbox
          {...viewerHandOffs}
          viewKey={stage.lightboxKey}
          open={stage.lightboxOpen}
          onOpenChange={stage.setLightboxOpen}
          src={stage.stageSrc}
          // A page that fails to load while stepping shows its own failure.
          onPrevious={
            stage.canStepBack
              ? () => stage.stepStage(-1).catch(() => {})
              : undefined
          }
          onNext={
            stage.canStepForward
              ? () => stage.stepStage(1).catch(() => {})
              : undefined
          }
          onDelete={
            stageItem ? () => stage.deleteGalleryItem(stageItem.id) : undefined
          }
          onUpscale={
            stageItem && imageTab
              ? () => gallery.onUpscale(stageItem)
              : undefined
          }
          onRemoveBackground={
            stageItem && imageTab
              ? () => {
                  // The store shows its own failure.
                  gallery.onRemoveBackground(stageItem).catch(() => {})
                }
              : undefined
          }
          imageActions={imageActions}
          onCopy={
            stageItem
              ? () => {
                  // The store shows its own failure.
                  gallery.onCopy(stageItem.id).catch(() => {})
                }
              : undefined
          }
          onSaveAs={
            stageItem
              ? () => {
                  // The store shows its own failure.
                  gallery.onSaveAs(stageItem.id).catch(() => {})
                }
              : undefined
          }
          onReveal={
            stageItem
              ? () => {
                  // The store shows its own failure.
                  gallery.onReveal(stageItem.id).catch(() => {})
                }
              : undefined
          }
          info={stageRecipe ? imageInfo(stageRecipe, advanced.loraPacks) : null}
          // The action says itself when the image can't be found or loaded.
          onShowSource={(id) => {
            gallery.onShowSource(id).catch(() => {})
          }}
        />
      ) : null}
    </>
  )
}
