"use client"

import { useState } from "react"
import { ImageIcon, KeyRoundIcon, UserRoundXIcon } from "lucide-react"
import {
  CatalogCardFacts,
  CatalogCardPicture,
  catalogCardClassName,
} from "@/components/catalog/catalog-card"
import { LicenseBadge } from "@/components/catalog/license-info"
import { VramFitBadge } from "@/components/catalog/vram-fit-badge"
import {
  FirstRunErrorAlert,
  FirstRunHostErrorAlert,
} from "@/components/shell/first-run-error-alert"
import { SectionLabel } from "@/components/shell/section-label"
import {
  Alert,
  AlertAction,
  AlertDescription,
  AlertTitle,
} from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import {
  needsAccount,
  noAccountPick,
  partitionRecommended,
  recommendedBlurb,
} from "@/lib/first-run"
import { formatBytes } from "@/lib/format"
import {
  blueprintVramFit,
  vramRequirementLabel,
  type VramFit,
} from "@/lib/hardware-fit"
import { gallerySrc, type Blueprint } from "@/lib/host"
import { SelectionMark } from "./option-card"
import { FirstRunStepFrame, useStageBusy } from "./step-frame"

/**
 * Blueprint step: pick the first Official Blueprint to install. Each card shows its
 * download size, VRAM need, whether it fits the detected GPU and whether it needs a free
 * account; Recommended only lists picks that fit. An empty Catalog shows its load error
 * with Retry instead of an empty grid. After the user backs out of a token dialog
 * (`accountDeclined`), it suggests the best pick that needs no account.
 */
export function BlueprintStep({
  catalog,
  catalogError,
  vramGb,
  sizesProbing,
  selectedId,
  checkingAccount = false,
  accountDeclined = false,
  onSelect,
  onRetryCatalog,
  onContinue,
  onBack,
}: {
  catalog: Blueprint[]
  catalogError: string | null
  /** Detected VRAM in GB; null when unknown (no fit badges, every featured pick shown). */
  vramGb: number | null
  /** Download sizes are still being looked up. */
  sizesProbing: boolean
  selectedId: string | null
  /** Continue is checking the pick's token and licences (or a dialog for them is open). */
  checkingAccount?: boolean
  /** The user cancelled a token or licence dialog for the current pick. */
  accountDeclined?: boolean
  onSelect: (id: string) => void
  /** Reload the Catalog; resolves once it is done (whether or not it worked). */
  onRetryCatalog: () => Promise<void>
  onContinue: () => void
  onBack: () => void
}) {
  const stageBusy = useStageBusy()
  const [retrying, setRetrying] = useState(false)
  const { recommended, rest } = partitionRecommended(catalog, vramGb)
  // While the pick's account is checked, the pick and the step stay put: Continue moves
  // on with whatever is selected once the check passes.
  const select = (id: string) => {
    if (!checkingAccount) onSelect(id)
  }
  const card = { vramGb, sizesProbing, selectedId, onSelect: select }
  const selected = catalog.find((b) => b.id === selectedId) ?? null
  const suggestion =
    accountDeclined && !checkingAccount && selected && needsAccount(selected)
      ? noAccountPick(catalog, vramGb)
      : null

  async function retry() {
    setRetrying(true)
    try {
      await onRetryCatalog()
    } finally {
      setRetrying(false)
    }
  }

  return (
    <FirstRunStepFrame
      step="blueprint"
      title="Pick your first Blueprint"
      wide
      onBack={onBack}
      backDisabled={checkingAccount}
      primary={
        <Button
          type="button"
          disabled={!selected || stageBusy || checkingAccount}
          onClick={onContinue}
        >
          {checkingAccount ? "Checking…" : "Continue"}
        </Button>
      }
    >
      <div className="flex min-h-0 flex-1 flex-col gap-3">
        <p className="shrink-0 text-center text-sm text-muted-foreground">
          {recommended.length > 0 || catalog.length === 0
            ? "Official Blueprints only. Start with a recommended pick."
            : "Official Blueprints only. None of our usual picks fit your GPU, so choose one marked “Fits your GPU”."}
          <br />
          You can install more later from the library.
        </p>
        {suggestion && selected ? (
          <Alert
            variant="info"
            className="mx-auto w-full max-w-lg shrink-0"
            role="status"
          >
            <UserRoundXIcon />
            <AlertTitle>No {accountProviders(selected)} account?</AlertTitle>
            <AlertDescription>
              {suggestion.name} needs no account. Pick it to install without
              one.
            </AlertDescription>
            <AlertAction>
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => select(suggestion.id)}
              >
                Use {suggestion.name}
              </Button>
            </AlertAction>
          </Alert>
        ) : null}
        {catalog.length === 0 ? (
          <div className="mx-auto flex w-full max-w-lg flex-col items-center gap-3">
            {catalogError ? (
              <FirstRunHostErrorAlert
                error={catalogError}
                fallbackTitle="Could not load Blueprints"
              />
            ) : (
              <FirstRunErrorAlert
                title="No Blueprints found"
                description="No Official Blueprints are available right now. Try again, or restart the app."
              />
            )}
            <Button
              type="button"
              variant="outline"
              disabled={retrying || stageBusy}
              onClick={() => {
                // The retry shows its own failure (catalogError).
                retry().catch(() => {})
              }}
            >
              {retrying ? "Retrying…" : "Retry"}
            </Button>
          </div>
        ) : null}
        <div className="relative min-h-0 flex-1">
          <ScrollArea className="absolute inset-0" scrollFade scrollbarGutter>
            <div className="space-y-5 pb-2">
              {recommended.length > 0 ? (
                <BlueprintGridSection
                  title="Recommended"
                  items={recommended}
                  blurbFor={recommendedBlurb}
                  {...card}
                />
              ) : null}
              {rest.length > 0 ? (
                <BlueprintGridSection
                  title="More Official"
                  items={rest}
                  {...card}
                />
              ) : null}
            </div>
          </ScrollArea>
        </div>
      </div>
    </FirstRunStepFrame>
  )
}

function BlueprintGridSection({
  title,
  items,
  vramGb,
  sizesProbing,
  selectedId,
  onSelect,
  blurbFor,
}: {
  title: string
  items: Blueprint[]
  vramGb: number | null
  sizesProbing: boolean
  selectedId: string | null
  onSelect: (id: string) => void
  blurbFor?: (id: string) => string | null
}) {
  return (
    <section className="flex flex-col gap-3">
      <SectionLabel>{title}</SectionLabel>
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
        {items.map((bp) => (
          <BlueprintChoice
            key={bp.id}
            bp={bp}
            description={blurbFor?.(bp.id) ?? bp.description}
            fit={blueprintVramFit(bp.minimumVramGb, vramGb)}
            sizesProbing={sizesProbing}
            selected={selectedId === bp.id}
            onSelect={() => onSelect(bp.id)}
          />
        ))}
      </div>
    </section>
  )
}

function BlueprintChoice({
  bp,
  description,
  fit,
  sizesProbing,
  selected,
  onSelect,
}: {
  bp: Blueprint
  description: string
  fit: VramFit | null
  sizesProbing: boolean
  selected: boolean
  onSelect: () => void
}) {
  const facts = [
    bp.totalSizeBytes != null
      ? `${formatBytes(bp.totalSizeBytes)} download`
      : sizesProbing
        ? "Checking size…"
        : null,
    vramRequirementLabel(bp.minimumVramGb),
  ].filter(Boolean)
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onSelect}
      className={catalogCardClassName(selected, "group")}
    >
      <CatalogCardPicture
        src={bp.thumbnailPath ? gallerySrc(bp.thumbnailPath) : null}
        fallbackIcon={ImageIcon}
        badges={
          <>
            <VramFitBadge fit={fit} className="backdrop-blur-sm" />
            <LicenseBadge
              license={bp.license}
              tooltip={false}
              className="backdrop-blur-sm"
            />
          </>
        }
      >
        {selected ? (
          <SelectionMark
            selected
            className="absolute top-2 right-2 size-5 shadow-sm"
          />
        ) : null}
      </CatalogCardPicture>
      <span className="flex flex-col gap-0.5 p-2.5">
        <span className="line-clamp-1 text-sm font-medium">{bp.name}</span>
        {description ? (
          <span className="line-clamp-2 text-xs text-muted-foreground">
            {description}
          </span>
        ) : null}
        {needsAccount(bp) ? (
          <span className="flex items-center gap-1 text-xs text-warning-foreground">
            <KeyRoundIcon className="size-3 shrink-0" aria-hidden />
            {accountNote(bp)}
          </span>
        ) : null}
        {facts.length > 0 ? (
          <CatalogCardFacts>{facts.join(" · ")}</CatalogCardFacts>
        ) : null}
      </span>
    </button>
  )
}

/** Which accounts a pick needs, in words ("Hugging Face", "CivitAI" or both). */
function accountProviders(bp: Blueprint): string {
  if (bp.requiresHfToken && bp.requiresCivitaiToken) {
    return "Hugging Face or CivitAI"
  }
  return bp.requiresCivitaiToken ? "CivitAI" : "Hugging Face"
}

/** The card's note for a pick that needs a free account. */
function accountNote(bp: Blueprint): string {
  if (bp.requiresHfToken && bp.requiresCivitaiToken) {
    return "Needs free Hugging Face and CivitAI accounts"
  }
  return bp.requiresCivitaiToken
    ? "Needs a free CivitAI account"
    : "Needs a free Hugging Face account"
}
