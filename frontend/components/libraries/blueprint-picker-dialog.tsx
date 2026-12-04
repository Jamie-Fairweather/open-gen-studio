"use client"

import {
  CheckIcon,
  DownloadIcon,
  ImageIcon,
  KeyRoundIcon,
  SearchIcon,
  Trash2Icon,
  TriangleAlertIcon,
} from "lucide-react"
import { useMemo, useState } from "react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogDescription,
  DialogHeader,
  DialogPanel,
  DialogPopup,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Spinner } from "@/components/ui/spinner"
import { WithTooltip } from "@/components/ui/tooltip"
import {
  catalogInstallLabel,
  catalogOriginLabel,
  isInstalled,
} from "@/lib/blueprint-helpers"
import { ARCHES } from "@/lib/creator-arches"
import { formatBytes } from "@/lib/format"
import { blueprintVramFit, vramRequirementLabel } from "@/lib/hardware-fit"
import { packThumbnailSrc, type Blueprint } from "@/lib/host"
import { cn } from "@/lib/utils"
import { VramFitBadge } from "./vram-fit-badge"

function archLabel(arch: string): string {
  return ARCHES.find((a) => a.id === arch)?.label ?? arch
}

/** Live install progress for one blueprint: stage, current file, and byte counts. */
export type BlueprintInstallProgress = {
  blueprintId: string
  stage: string
  message: string
  modelIndex: number
  modelTotal: number
  filename?: string | null
  /** Current file bytes (not whole-blueprint). */
  downloaded: number
  total: number | null
  bytesPerSec: number
}

/** One pending model file in the Downloads queue. */
export type DownloadModelItem = {
  blueprintId: string
  blueprintName: string
  filename: string
  path: string
  role?: string
}

type BlueprintPickerDialogProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
  blueprints: Blueprint[]
  selectedId: string | null
  installingId: string | null
  queuedIds?: string[]
  sizesProbing: boolean
  /** Detected VRAM in GB for the "Fits your GPU" badges; null/omitted hides them. */
  vramGb?: number | null
  /** The only installed Official Blueprint, if just one is left: uninstalling it gets a warning. */
  soleOfficialId?: string | null
  onSelect: (id: string) => void
  onInstall: (id: string) => void
  onUninstall: (id: string) => void
}

/**
 * Catalog picker: search, select, install, or uninstall user/official blueprints. Cards show
 * the manifest's VRAM need and whether it fits the detected GPU.
 */
export function BlueprintPickerDialog({
  open,
  onOpenChange,
  blueprints,
  selectedId,
  installingId,
  queuedIds = [],
  sizesProbing,
  vramGb = null,
  soleOfficialId = null,
  onSelect,
  onInstall,
  onUninstall,
}: BlueprintPickerDialogProps) {
  const [query, setQuery] = useState("")
  const [pendingUninstall, setPendingUninstall] = useState<{
    id: string
    name: string
  } | null>(null)

  const sorted = useMemo(() => {
    const q = query.trim().toLowerCase()
    const filtered = q
      ? blueprints.filter(
          (bp) =>
            bp.name.toLowerCase().includes(q) ||
            bp.description.toLowerCase().includes(q) ||
            bp.arch.toLowerCase().includes(q) ||
            archLabel(bp.arch).toLowerCase().includes(q) ||
            bp.id.toLowerCase().includes(q)
        )
      : blueprints

    return [...filtered].sort((a, b) => a.name.localeCompare(b.name))
  }, [blueprints, query])

  const installed = sorted.filter(isInstalled)
  const notInstalled = sorted.filter((bp) => !isInstalled(bp))

  const renderCard = (bp: Blueprint) => (
    <BlueprintCard
      key={bp.id}
      bp={bp}
      vramGb={vramGb}
      selected={selectedId === bp.id}
      installing={installingId === bp.id}
      queued={queuedIds.includes(bp.id)}
      sizesProbing={sizesProbing}
      onSelect={() => {
        onSelect(bp.id)
        if (isInstalled(bp)) onOpenChange(false)
      }}
      onInstall={() => onInstall(bp.id)}
      onRequestUninstall={() =>
        setPendingUninstall({ id: bp.id, name: bp.name })
      }
    />
  )

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogPopup
        className="h-[90dvh] w-[90vw] max-w-[90vw] sm:max-w-[90vw]"
        showCloseButton
      >
        <DialogHeader>
          <DialogTitle>Blueprints</DialogTitle>
          <DialogDescription>
            Catalog Blueprints, split by installed. Official and Mine are pills.
            Progress lives in Downloads.
          </DialogDescription>
          <div className="relative mt-2">
            <SearchIcon className="pointer-events-none absolute top-1/2 left-3 z-10 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input
              className="h-10 rounded-xl bg-muted/60 **:[input]:h-10 **:[input]:ps-9 **:[input]:leading-10 sm:**:[input]:h-10 sm:**:[input]:leading-10"
              placeholder="Search…"
              aria-label="Search blueprints"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>
        </DialogHeader>
        <DialogPanel>
          {sorted.length === 0 ? (
            <p className="py-12 text-center text-sm text-muted-foreground">
              No blueprints match your search
            </p>
          ) : (
            <div className="flex flex-col gap-8 pb-6">
              <BlueprintGridSection title={catalogInstallLabel(true)}>
                {installed.map(renderCard)}
              </BlueprintGridSection>
              <BlueprintGridSection title={catalogInstallLabel(false)}>
                {notInstalled.map(renderCard)}
              </BlueprintGridSection>
            </div>
          )}
        </DialogPanel>
      </DialogPopup>

      <AlertDialog
        open={pendingUninstall != null}
        onOpenChange={(next) => {
          if (!next) setPendingUninstall(null)
        }}
      >
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Uninstall blueprint?</AlertDialogTitle>
            <AlertDialogDescription>
              Remove weight files for{" "}
              <span className="font-medium text-foreground">
                {pendingUninstall?.name}
              </span>
              . Files still used by other installed blueprints are kept.
            </AlertDialogDescription>
            {pendingUninstall && pendingUninstall.id === soleOfficialId ? (
              <Alert variant="warning">
                <TriangleAlertIcon />
                <AlertTitle>Last Official Blueprint</AlertTitle>
                <AlertDescription>
                  No Official Blueprint will be left installed, and setup
                  won&apos;t run again. Install another one here when you want
                  to use one.
                </AlertDescription>
              </Alert>
            ) : null}
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                if (pendingUninstall) onUninstall(pendingUninstall.id)
                setPendingUninstall(null)
              }}
            >
              Uninstall
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </Dialog>
  )
}

function BlueprintGridSection({
  title,
  children,
}: {
  title: string
  children: React.ReactNode
}) {
  if (Array.isArray(children) && children.length === 0) return null
  return (
    <section className="flex flex-col gap-3">
      <h3 className="text-sm font-medium text-muted-foreground">{title}</h3>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5">
        {children}
      </div>
    </section>
  )
}

function BlueprintCard({
  bp,
  vramGb,
  selected,
  installing,
  queued,
  sizesProbing,
  onSelect,
  onInstall,
  onRequestUninstall,
}: {
  bp: Blueprint
  vramGb: number | null
  selected: boolean
  installing: boolean
  queued: boolean
  sizesProbing: boolean
  onSelect: () => void
  onInstall: () => void
  onRequestUninstall: () => void
}) {
  const installed = isInstalled(bp)
  const vramLabel = vramRequirementLabel(bp.minimumVramGb)
  const sizeTotal = bp.totalSizeBytes
  const sizeLocal = bp.localSizeBytes
  const sizeLabel =
    sizeTotal != null
      ? `${formatBytes(sizeLocal)} / ${formatBytes(sizeTotal)}`
      : sizesProbing
        ? "checking size…"
        : sizeLocal > 0
          ? `${formatBytes(sizeLocal)} on disk`
          : null

  return (
    <article
      className={cn(
        "flex flex-col overflow-hidden rounded-xl border bg-card text-left transition-colors",
        selected
          ? "border-primary ring-1 ring-primary/40"
          : "border-border hover:border-white/20"
      )}
    >
      <button
        type="button"
        className="group relative aspect-[4/3] w-full cursor-pointer overflow-hidden bg-muted text-left"
        onClick={onSelect}
      >
        {bp.thumbnailPath ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={packThumbnailSrc(bp.thumbnailPath)}
            alt=""
            className="absolute inset-0 size-full object-cover transition-transform duration-300 group-hover:scale-[1.02]"
          />
        ) : (
          <div className="absolute inset-0 flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-950">
            <ImageIcon className="size-10 text-muted-foreground opacity-40 transition-opacity group-hover:opacity-70" />
          </div>
        )}
        <div className="absolute inset-x-0 bottom-0 flex flex-wrap gap-1.5 p-2">
          {bp.arch ? (
            <Badge
              variant="secondary"
              className="rounded-md bg-black/55 text-[10px] text-white backdrop-blur-sm"
            >
              {archLabel(bp.arch)}
            </Badge>
          ) : null}
          <Badge
            variant="secondary"
            className="rounded-md bg-black/55 text-[10px] text-white backdrop-blur-sm"
          >
            {catalogOriginLabel(bp.source)}
          </Badge>
          <VramFitBadge
            fit={blueprintVramFit(bp.minimumVramGb, vramGb)}
            className="backdrop-blur-sm"
          />
          {bp.requiresHfToken ? (
            <WithTooltip label="Requires a Hugging Face token in Settings">
              <Badge
                variant="warning"
                className="rounded-md text-[10px] backdrop-blur-sm"
              >
                <KeyRoundIcon className="size-3" />
                HF token
              </Badge>
            </WithTooltip>
          ) : null}
          {bp.requiresCivitaiToken ? (
            <WithTooltip label="Requires a CivitAI API key in Settings">
              <Badge
                variant="warning"
                className="rounded-md text-[10px] backdrop-blur-sm"
              >
                <KeyRoundIcon className="size-3" />
                CivitAI
              </Badge>
            </WithTooltip>
          ) : null}
        </div>
      </button>

      <div className="flex flex-1 flex-col gap-2 p-3">
        <div className="min-w-0">
          <h4 className="flex items-center gap-1.5 truncate leading-tight font-medium">
            {bp.requiresHfToken || bp.requiresCivitaiToken ? (
              <KeyRoundIcon
                className="size-3.5 shrink-0 text-amber-500"
                aria-label={
                  bp.requiresHfToken && bp.requiresCivitaiToken
                    ? "Requires Hugging Face and CivitAI tokens"
                    : bp.requiresCivitaiToken
                      ? "Requires CivitAI API key"
                      : "Requires Hugging Face token"
                }
              />
            ) : null}
            <span className="truncate">{bp.name}</span>
          </h4>
          <p className="mt-1 line-clamp-4 text-xs leading-snug text-muted-foreground">
            {bp.description || `${bp.runtime} blueprint`}
          </p>
        </div>
        <p className="font-mono text-[11px] text-muted-foreground">
          {bp.modelsReady}/{bp.modelCount} models
          {sizeLabel ? ` · ${sizeLabel}` : ""}
          {vramLabel ? ` · ${vramLabel}` : ""}
        </p>

        <div className="mt-auto flex gap-2 pt-1">
          <Button
            type="button"
            size="sm"
            variant={selected ? "default" : "outline"}
            className="min-w-0 flex-1"
            onClick={onSelect}
          >
            {selected ? (
              <>
                <CheckIcon />
                Selected
              </>
            ) : (
              "Select"
            )}
          </Button>
          {installing ? (
            <WithTooltip label="Downloading models">
              <Button type="button" size="sm" variant="outline" disabled>
                <Spinner className="size-3.5" />
                Downloading
              </Button>
            </WithTooltip>
          ) : queued ? (
            <WithTooltip label="Queued in Downloads">
              <Button type="button" size="sm" variant="outline" disabled>
                Queued
              </Button>
            </WithTooltip>
          ) : installed ? (
            <WithTooltip label="Remove unused weight files">
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={onRequestUninstall}
              >
                <Trash2Icon />
                Uninstall
              </Button>
            </WithTooltip>
          ) : (
            <WithTooltip label="Download models">
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={onInstall}
              >
                <DownloadIcon />
                {bp.modelsReady > 0 ? "Resume" : "Install"}
              </Button>
            </WithTooltip>
          )}
        </div>
      </div>
    </article>
  )
}
