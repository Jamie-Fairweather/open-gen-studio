"use client"

import { DownloadIcon, FolderOpenIcon, Trash2Icon } from "lucide-react"
import { useCallback, useEffect, useState } from "react"
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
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
  listLoras,
  listModelFiles,
  listUpscalers,
  onLorasUpdated,
  onUpscalersUpdated,
  openModelsDir,
  type LoraPack,
  type ModelFileEntry,
  type UpscaleModelInfo,
} from "@/lib/host"
import { Tabs, TabsList, TabsPanel, TabsTab } from "@/components/ui/tabs"
import { restorerName } from "@/lib/blueprint-helpers"
import { pickableLoraPacks } from "@/lib/lora-packs"
import { formatBytes } from "@/lib/format"
import { createListenerScope } from "@/lib/host/listener-scope"
import { notifyHostError } from "@/lib/host-error"
import { cn } from "@/lib/utils"
import { archLabel, isRecipeArch, type RecipeArch } from "@/lib/arch"
import { LicenseNote } from "./license-info"

type ModelsLibraryBodyProps = {
  /** When set, Install buttons target this arch first. */
  preferArch?: string | null
  /** Global download queue - LoRA install. */
  onInstallLora?: (id: string, arch: RecipeArch) => void
  /** Global download queue - upscale model install. */
  onInstallUpscaler?: (id: string) => void
  /** Remove an installed upscale model's files (after the user confirms). */
  onUninstallUpscaler?: (id: string) => void
  /**
   * `id:arch` keys of LoRA variants installing or queued, from the download queue. Busy
   * comes only from the queue: a click that stops at a token dialog, is cancelled or
   * fails never queues anything, so the button can't get stuck on "…".
   */
  loraBusyKeys?: readonly string[]
  /** Upscale model ids installing, queued, or just clicked (see `pendingUpscaleIds`). */
  upscaleBusyIds?: readonly string[]
}

/** The library's three views, shown as real tabs (arrow keys, selected state). */
type LibraryTab = "loras" | "upscale" | "files"

type ModelsLibraryDialogProps = ModelsLibraryBodyProps & {
  open: boolean
  onOpenChange: (open: boolean) => void
}

function ModelsLibraryBody({
  preferArch,
  onInstallLora,
  onInstallUpscaler,
  onUninstallUpscaler,
  loraBusyKeys = [],
  upscaleBusyIds = [],
}: ModelsLibraryBodyProps) {
  const [tab, setTab] = useState<LibraryTab>("loras")
  const [pendingUninstall, setPendingUninstall] =
    useState<UpscaleModelInfo | null>(null)
  const [files, setFiles] = useState<ModelFileEntry[] | null>(null)
  const [packs, setPacks] = useState<LoraPack[] | null>(null)
  const [upscalers, setUpscalers] = useState<UpscaleModelInfo[] | null>(null)

  const refresh = useCallback(() => {
    void listLoras()
      .then(setPacks)
      .catch((e) => {
        notifyHostError(e, "Couldn't load LoRAs")
        setPacks([])
      })
    void listUpscalers()
      .then(setUpscalers)
      .catch((e) => {
        notifyHostError(e, "Couldn't load upscalers")
        setUpscalers([])
      })
    void listModelFiles()
      .then(setFiles)
      .catch((e) => {
        notifyHostError(e, "Couldn't load model files")
        setFiles([])
      })
  }, [])

  useEffect(() => {
    refresh()
    // The lists reload on `*://updated`, which follows every install's end: a failed or
    // cancelled job keeps the steps it finished (a SeedVR2 VAE before its weights).
    const listeners = createListenerScope()
    listeners.add(onLorasUpdated(() => refresh()))
    listeners.add(onUpscalersUpdated(() => refresh()))
    return () => listeners.dispose()
  }, [refresh])

  const list = files ?? []
  const totalBytes = list.reduce((sum, f) => sum + f.bytes, 0)
  // The user's own packs; Official helpers live in their Blueprint's LoRA panel.
  const loraList = pickableLoraPacks(packs ?? [])
  const upscaleList = upscalers ?? []

  return (
    <>
      <DialogHeader>
        <DialogTitle>Models library</DialogTitle>
        <DialogDescription>
          Shared weights, LoRAs, and upscalers
          {files && files.length > 0
            ? ` · ${files.length} files · ${formatBytes(totalBytes)}`
            : null}
        </DialogDescription>
      </DialogHeader>
      <DialogPanel className="max-h-[55vh] overflow-y-auto">
        <Tabs
          value={tab}
          onValueChange={(next) => setTab(next as LibraryTab)}
          className="gap-3"
        >
          <TabsList className="w-full">
            <TabsTab value="loras">LoRAs</TabsTab>
            <TabsTab value="upscale">Upscale</TabsTab>
            <TabsTab value="files">Files</TabsTab>
          </TabsList>

          <TabsPanel value="loras">
            <div className="space-y-3">
              {packs == null ? (
                <p className="text-sm text-muted-foreground">Loading…</p>
              ) : loraList.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  No LoRA packs yet. Add your own in Creator → LoRA.
                </p>
              ) : (
                <ul className="space-y-2">
                  {loraList.map((pack) => (
                    <li
                      key={pack.id}
                      className="rounded-xl border border-border/50 bg-card/40 px-3 py-2.5"
                    >
                      <div className="min-w-0">
                        <p className="truncate text-sm font-medium">
                          {pack.name}
                        </p>
                        <p className="mt-0.5 text-2xs text-muted-foreground">
                          {pack.variantsReady}/{pack.variantCount} files
                          {" · "}
                          {pack.arches.map(archLabel).join(", ")}
                        </p>
                      </div>
                      <div className="mt-2 flex flex-wrap gap-1.5">
                        {pack.variants.map((v) => {
                          const key = `${pack.id}:${v.arch}`
                          const prefer =
                            preferArch != null && v.arch === preferArch
                          const busy = loraBusyKeys.includes(key)
                          return (
                            <Button
                              key={v.arch}
                              type="button"
                              size="sm"
                              variant={v.ready ? "secondary" : "outline"}
                              className={cn(
                                "rounded-full before:hidden",
                                prefer && !v.ready && "border-primary/50"
                              )}
                              disabled={v.ready || busy}
                              onClick={() => {
                                if (!isRecipeArch(v.arch)) return
                                onInstallLora?.(pack.id, v.arch)
                              }}
                            >
                              {!v.ready ? (
                                <DownloadIcon className="size-3.5" />
                              ) : null}
                              {archLabel(v.arch)}
                              {v.ready ? " ✓" : busy ? "…" : ""}
                            </Button>
                          )
                        })}
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </TabsPanel>
          <TabsPanel value="upscale">
            <div className="space-y-3">
              {upscalers == null ? (
                <p className="text-sm text-muted-foreground">Loading…</p>
              ) : upscaleList.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  No Official upscalers listed.
                </p>
              ) : (
                <ul className="space-y-2">
                  {upscaleList.map((model) => {
                    const busy = upscaleBusyIds.includes(model.id)
                    return (
                      <li
                        key={model.id}
                        className="flex items-start justify-between gap-3 rounded-xl border border-border/50 bg-card/40 px-3 py-2.5"
                      >
                        <div className="min-w-0">
                          <p className="truncate text-sm font-medium">
                            {model.name}
                          </p>
                          <p className="mt-0.5 text-2xs text-muted-foreground">
                            Official · {restorerName(model) ?? "SR"} ·{" "}
                            {model.scale}× · {model.filename}
                          </p>
                          {model.description ? (
                            <p className="mt-1 text-2xs text-muted-foreground">
                              {model.description}
                            </p>
                          ) : null}
                          {/* Descriptions no longer name the license: it shows here. */}
                          <LicenseNote
                            license={model.license}
                            className="mt-1"
                          />
                        </div>
                        {model.ready && onUninstallUpscaler ? (
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="shrink-0 rounded-full before:hidden"
                            aria-label={`Uninstall ${model.name}`}
                            onClick={() => setPendingUninstall(model)}
                          >
                            <Trash2Icon className="size-3.5" />
                            Uninstall
                          </Button>
                        ) : (
                          <Button
                            type="button"
                            size="sm"
                            variant={model.ready ? "secondary" : "outline"}
                            className="shrink-0 rounded-full before:hidden"
                            disabled={model.ready || busy}
                            onClick={() => onInstallUpscaler?.(model.id)}
                          >
                            {!model.ready ? (
                              <DownloadIcon className="size-3.5" />
                            ) : null}
                            {model.ready ? "Ready" : busy ? "…" : "Install"}
                          </Button>
                        )}
                      </li>
                    )
                  })}
                </ul>
              )}
              <p className="text-2xs text-muted-foreground">
                Used from Advanced → Refine on any image blueprint. Ultimate SD
                Upscale is a separate custom node installed from Refine.
              </p>
            </div>
          </TabsPanel>
          <TabsPanel value="files">
            {files == null ? (
              <p className="text-sm text-muted-foreground">Loading…</p>
            ) : list.length === 0 ? (
              <p className="text-sm text-muted-foreground">
                No model files yet. Install a blueprint or LoRA to download
                weights here.
              </p>
            ) : (
              <ul className="space-y-1.5 font-mono text-2xs select-text">
                {list.map((f) => (
                  <li
                    key={f.relativePath}
                    className="flex items-baseline justify-between gap-3 border-b border-border/40 py-1.5 last:border-0"
                  >
                    <span className="min-w-0 truncate text-muted-foreground">
                      {f.relativePath}
                    </span>
                    <span className="shrink-0 text-foreground/80 tabular-nums">
                      {formatBytes(f.bytes)}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </TabsPanel>
        </Tabs>
      </DialogPanel>
      <DialogFooter>
        <DialogClose render={<Button type="button" variant="outline" />}>
          Close
        </DialogClose>
        <Button
          type="button"
          variant="secondary"
          onClick={() => {
            void openModelsDir().catch((e) =>
              notifyHostError(e, "Could not open folder")
            )
          }}
        >
          <FolderOpenIcon />
          Open folder
        </Button>
      </DialogFooter>

      <AlertDialog
        open={pendingUninstall != null}
        onOpenChange={(next) => {
          if (!next) setPendingUninstall(null)
        }}
      >
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Uninstall upscaler?</AlertDialogTitle>
            <AlertDialogDescription>
              Remove the weight files of{" "}
              <span className="font-medium text-foreground">
                {pendingUninstall?.name}
              </span>
              .{" "}
              {pendingUninstall && restorerName(pendingUninstall)
                ? `The ${pendingUninstall.kind === "supir" ? "SDXL checkpoint" : "SeedVR2 VAE"} it shares stays while something else needs it.`
                : "Files still used by something else are kept."}{" "}
              You can install it again later.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                if (pendingUninstall) onUninstallUpscaler?.(pendingUninstall.id)
                setPendingUninstall(null)
              }}
            >
              Uninstall
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </>
  )
}

/**
 * Shared weights browser: LoRA variants, upscalers, and on-disk files. The popup only
 * mounts while the dialog is open or closing, so the body loads fresh lists on each
 * opening and keeps its content through the close animation.
 */
export function ModelsLibraryDialog({
  open,
  onOpenChange,
  ...body
}: ModelsLibraryDialogProps) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogPopup className="max-w-lg">
        <ModelsLibraryBody {...body} />
      </DialogPopup>
    </Dialog>
  )
}
