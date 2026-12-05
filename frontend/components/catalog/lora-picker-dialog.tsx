"use client"

import {
  archLabel,
  isRecipeArch,
  loraVariantFor,
  type RecipeArch,
} from "@/lib/arch"
import {
  LayersIcon,
  PlusIcon,
  SearchIcon,
  TriangleAlertIcon,
} from "lucide-react"
import { useEffect, useMemo, useState } from "react"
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
  DialogDescription,
  DialogHeader,
  DialogPanel,
  DialogPopup,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { catalogInstallLabel, loraTriggerWords } from "@/lib/blueprint-helpers"
import { pickableLoraPacks } from "@/lib/lora-packs"
import {
  listBrokenLoras,
  packThumbnailSrc,
  type BrokenLoraPack,
  type LoraPack,
  type LoraVariantInfo,
} from "@/lib/host"
import {
  CatalogBadge,
  CatalogCardActions,
  CatalogCardFacts,
  CatalogCardPicture,
  catalogCardClassName,
} from "./catalog-card"

type LoraPickerDialogProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
  packs: LoraPack[]
  /** When set, only packs with a variant that runs on this arch (its own or its LoRA family's) are shown. */
  arch?: string | null
  /** Pack ids already on the generate stack. */
  selectedIds?: string[]
  installingKey?: string | null
  /** `id:arch` keys waiting in the download queue. */
  queuedKeys?: string[]
  onSelect: (id: string) => void
  onInstall: (id: string, arch: RecipeArch) => void
  onUninstall: (id: string, arch: RecipeArch) => void
  /** Go to the Creator, where the user adds their own LoRA (the empty list offers it). */
  onOpenCreator?: () => void
}

/**
 * The one variant a card shows, installs and uninstalls: the one the open arch
 * loads (its own, else its LoRA family's: `sdxl` on Pony), or the pack's first
 * variant when no arch is set. Readiness, the install target and the
 * Downloading / Queued key all come from it, so they never disagree.
 */
function variantForArch(
  pack: LoraPack,
  arch: string | null | undefined
): LoraVariantInfo | null {
  if (!arch) return pack.variants[0] ?? null
  return loraVariantFor(pack.variants, arch)
}

function isReadyForArch(pack: LoraPack, arch: string | null | undefined) {
  const v = variantForArch(pack, arch)
  return v?.ready ?? false
}

/** Download-queue key (`id:arch`) for a pack's variant, or null with none. */
function installKey(pack: LoraPack, variant: LoraVariantInfo | null) {
  return variant ? `${pack.id}:${variant.arch}` : null
}

/**
 * Pack folders the library leaves out (bad manifest), loaded while the picker is open
 * and again whenever the catalog reloads, so a fixed or newly broken pack shows up.
 */
function useBrokenLoras(open: boolean, packs: LoraPack[]): BrokenLoraPack[] {
  const [broken, setBroken] = useState<BrokenLoraPack[]>([])
  useEffect(() => {
    if (!open) return
    let cancelled = false
    listBrokenLoras()
      .then((list) => {
        if (!cancelled) setBroken(list)
      })
      .catch(() => {
        // Only an extra hint: the picker works the same without it.
        if (!cancelled) setBroken([])
      })
    return () => {
      cancelled = true
    }
  }, [open, packs])
  return broken
}

/** Catalog picker scoped to an arch: add to stack or install/uninstall files. */
export function LoraPickerDialog({
  open,
  onOpenChange,
  packs,
  arch,
  selectedIds = [],
  installingKey,
  queuedKeys = [],
  onSelect,
  onInstall,
  onUninstall,
  onOpenCreator,
}: LoraPickerDialogProps) {
  const [query, setQuery] = useState("")
  const [pendingUninstall, setPendingUninstall] = useState<{
    id: string
    name: string
    arch: RecipeArch
  } | null>(null)

  // Only the user's own packs: Official LoRAs are helpers a Blueprint offers itself.
  const mine = useMemo(() => pickableLoraPacks(packs), [packs])

  const sorted = useMemo(() => {
    const q = query.trim().toLowerCase()
    const scoped = arch
      ? mine.filter((p) => variantForArch(p, arch) != null)
      : mine
    const filtered = q
      ? scoped.filter(
          (p) =>
            p.name.toLowerCase().includes(q) ||
            p.description.toLowerCase().includes(q) ||
            p.id.toLowerCase().includes(q) ||
            p.arches.some((a) => a.toLowerCase().includes(q))
        )
      : scoped

    return [...filtered].sort((a, b) => a.name.localeCompare(b.name))
  }, [mine, arch, query])

  const installed = sorted.filter((p) => isReadyForArch(p, arch))
  const notInstalled = sorted.filter((p) => !isReadyForArch(p, arch))

  // A broken pack's arches are unknown, so it shows whatever arch is open. Only the
  // user's own: a broken Official helper is the app's to fix, never the user's.
  const broken = useBrokenLoras(open, packs)
  const visibleBroken = useMemo(() => {
    const q = query.trim().toLowerCase()
    const own = broken.filter((b) => b.source === "mine")
    return q
      ? own.filter(
          (b) =>
            b.folder.toLowerCase().includes(q) ||
            b.reason.toLowerCase().includes(q)
        )
      : own
  }, [broken, query])

  const renderCard = (pack: LoraPack) => {
    const variant = variantForArch(pack, arch)
    const a = variant?.arch
    const key = installKey(pack, variant)
    return (
      <LoraCard
        key={pack.id}
        pack={pack}
        arch={arch}
        variant={variant}
        selected={selectedIds.includes(pack.id)}
        installing={key != null && installingKey === key}
        queued={key != null && queuedKeys.includes(key)}
        onSelect={() => {
          onSelect(pack.id)
          onOpenChange(false)
        }}
        onInstall={() => {
          if (a && isRecipeArch(a)) onInstall(pack.id, a)
        }}
        onRequestUninstall={() => {
          if (a && isRecipeArch(a)) {
            setPendingUninstall({
              id: pack.id,
              name: pack.name,
              arch: a,
            })
          }
        }}
      />
    )
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogPopup className="max-w-5xl sm:max-w-5xl" showCloseButton>
        <DialogHeader>
          <DialogTitle>LoRAs</DialogTitle>
          <DialogDescription>
            {arch
              ? `Your LoRA packs for ${archLabel(arch)}. Add one to your stack; one that isn't installed downloads first.`
              : "Your LoRA packs steer the style and detail of your images. One that isn't installed downloads first; you can follow that in Downloads."}
          </DialogDescription>
          <div className="relative mt-2">
            <SearchIcon className="pointer-events-none absolute top-1/2 left-3 z-10 size-4 -translate-y-1/2 text-muted-foreground" />
            <Input
              className="h-10 rounded-xl bg-muted/60 **:[input]:h-10 **:[input]:ps-9 **:[input]:leading-10 sm:**:[input]:h-10 sm:**:[input]:leading-10"
              placeholder="Search…"
              aria-label="Search LoRAs"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>
        </DialogHeader>
        <DialogPanel className="max-h-[min(70vh,640px)]">
          <div className="flex flex-col gap-8 pb-6">
            {sorted.length === 0 ? (
              query.trim() ? (
                <p className="py-12 text-center text-sm text-muted-foreground">
                  No LoRA packs match your search
                </p>
              ) : (
                <AddYourOwnLoras
                  title={
                    mine.length === 0
                      ? "You haven't added any LoRAs yet"
                      : `None of your LoRA packs runs on ${arch ? archLabel(arch) : "this model"}`
                  }
                  onOpenCreator={
                    onOpenCreator
                      ? () => {
                          onOpenChange(false)
                          onOpenCreator()
                        }
                      : undefined
                  }
                />
              )
            ) : (
              <>
                <LoraGridSection title={catalogInstallLabel(true)}>
                  {installed.map(renderCard)}
                </LoraGridSection>
                <LoraGridSection title={catalogInstallLabel(false)}>
                  {notInstalled.map(renderCard)}
                </LoraGridSection>
              </>
            )}
            <BrokenLoraSection broken={visibleBroken} />
          </div>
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
            <AlertDialogTitle>Uninstall LoRA?</AlertDialogTitle>
            <AlertDialogDescription>
              Remove the{" "}
              <span className="font-medium text-foreground">
                {pendingUninstall?.arch}
              </span>{" "}
              weight file for{" "}
              <span className="font-medium text-foreground">
                {pendingUninstall?.name}
              </span>
              . Files still used by other installed LoRAs are kept.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                if (pendingUninstall) {
                  onUninstall(pendingUninstall.id, pendingUninstall.arch)
                }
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

function LoraGridSection({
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
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {children}
      </div>
    </section>
  )
}

/**
 * Empty list: the app ships no LoRA packs to pick, so say how to add your own (Creator →
 * LoRA, from a CivitAI or Hugging Face link), with a button there when the host gives one.
 */
function AddYourOwnLoras({
  title,
  onOpenCreator,
}: {
  title: string
  onOpenCreator?: () => void
}) {
  return (
    <div className="flex flex-col items-center gap-3 py-12 text-center">
      <LayersIcon aria-hidden className="size-6 text-muted-foreground" />
      <div className="flex max-w-md flex-col gap-1">
        <p className="text-sm font-medium text-foreground">{title}</p>
        <p className="text-xs text-muted-foreground">
          Add your own in Creator → LoRA: paste a CivitAI or Hugging Face link
          and it shows up here, ready to download and stack.
        </p>
      </div>
      {onOpenCreator ? (
        <Button type="button" size="sm" onClick={onOpenCreator}>
          <PlusIcon className="size-3.5" />
          Add a LoRA in Creator
        </Button>
      ) : null}
    </div>
  )
}

/** Packs that can't be loaded, each with what is wrong, so they don't just vanish. */
function BrokenLoraSection({ broken }: { broken: BrokenLoraPack[] }) {
  if (broken.length === 0) return null
  return (
    <section
      className="flex flex-col gap-3"
      aria-label="LoRA packs that can't load"
    >
      <h3 className="text-sm font-medium text-muted-foreground">
        Can&apos;t load
      </h3>
      <ul className="flex flex-col gap-2">
        {broken.map((b) => (
          <li
            key={`${b.source}:${b.folder}`}
            className="flex items-start gap-3 rounded-xl border border-destructive/30 bg-destructive/5 p-3"
          >
            <TriangleAlertIcon
              aria-hidden
              className="mt-0.5 size-4 shrink-0 text-destructive"
            />
            <div className="min-w-0 flex-1">
              <div className="flex min-w-0 items-center gap-2">
                <span className="truncate font-mono text-sm">{b.folder}</span>
              </div>
              <p className="mt-1 text-xs break-words text-muted-foreground">
                {b.reason}
              </p>
            </div>
          </li>
        ))}
      </ul>
    </section>
  )
}

function LoraCard({
  pack,
  arch,
  variant,
  selected,
  installing,
  queued,
  onSelect,
  onInstall,
  onRequestUninstall,
}: {
  pack: LoraPack
  arch?: string | null
  /** The variant this card installs and shows (see `variantForArch`). */
  variant: LoraVariantInfo | null
  selected: boolean
  installing: boolean
  queued: boolean
  onSelect: () => void
  onInstall: () => void
  onRequestUninstall: () => void
}) {
  const ready = variant?.ready ?? false
  const trigger = loraTriggerWords(pack, variant?.arch)[0]
  // The file's own model family: an SDXL LoRA picked for Pony says SDXL.
  const familyText = arch
    ? archLabel(variant?.arch ?? arch)
    : pack.arches.length <= 3
      ? pack.arches.map(archLabel).join(", ")
      : `${pack.arches.length} model families`

  return (
    <article className={catalogCardClassName(selected)}>
      <CatalogCardPicture
        src={pack.thumbnailPath ? packThumbnailSrc(pack.thumbnailPath) : null}
        fallbackIcon={LayersIcon}
        onSelect={onSelect}
        badges={<CatalogBadge>{familyText}</CatalogBadge>}
      />

      <div className="flex flex-1 flex-col gap-2 p-3">
        <div className="min-w-0">
          <h4 className="truncate leading-tight font-medium">{pack.name}</h4>
          <p className="mt-1 line-clamp-2 text-xs text-muted-foreground">
            {pack.description ||
              (trigger ? `Trigger: ${trigger}` : "LoRA pack")}
          </p>
        </div>
        <CatalogCardFacts>
          {pack.variantsReady}/{pack.variantCount} files
          {variant?.filename ? ` · ${variant.filename}` : ""}
        </CatalogCardFacts>

        <CatalogCardActions
          selected={selected}
          selectLabel="Add"
          selectedLabel="In stack"
          installing={installing}
          queued={queued}
          installed={ready}
          installingTooltip="Downloading — see Downloads"
          installTooltip="Download file"
          uninstallTooltip="Remove weight file if unused"
          onSelect={onSelect}
          onInstall={onInstall}
          onRequestUninstall={onRequestUninstall}
        />
      </div>
    </article>
  )
}
