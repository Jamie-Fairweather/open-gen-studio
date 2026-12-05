"use client"

import { ScaleIcon } from "lucide-react"
import { Badge } from "@/components/ui/badge"
import { WithTooltip } from "@/components/ui/tooltip"
import { openExternalUrl, type ModelLicense } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { licenseBadgeLabel } from "@/lib/model-license"
import { cn } from "@/lib/utils"

/**
 * Badge for a license that isn't plainly fine for commercial use ("Non-commercial",
 * "Revenue cap", "Check license"), with the terms as its tooltip: over a catalog card's
 * picture, or beside a model in a panel. Nothing for an open license or a model without one
 * (every Mine Blueprint and LoRA). A card that is itself a button passes `tooltip={false}`:
 * the badge then catches no pointer events, so a click on it still picks the card.
 */
export function LicenseBadge({
  license,
  tooltip = true,
  className,
}: {
  license: ModelLicense | null | undefined
  tooltip?: boolean
  className?: string
}) {
  const label = license ? licenseBadgeLabel(license.commercialUse) : null
  if (!license || !label) return null
  const badge = (
    <Badge
      variant="warning"
      className={cn(
        "rounded-md text-3xs",
        tooltip && "pointer-events-auto",
        className
      )}
    >
      <ScaleIcon className="size-3" aria-hidden />
      {label}
    </Badge>
  )
  if (!tooltip) return badge
  return (
    <WithTooltip label={`${license.name}: ${license.terms}`}>
      {badge}
    </WithTooltip>
  )
}

/**
 * A model's license in one line: the name, which opens the license in the browser, and the
 * commercial terms. Nothing when it has none. `className` sets the size where the line sits
 * in a denser panel.
 */
export function LicenseLine({
  license,
  className,
}: {
  license: ModelLicense | null | undefined
  className?: string
}) {
  if (!license) return null
  return (
    <p className={cn("text-2xs leading-snug text-muted-foreground", className)}>
      <button
        type="button"
        className="font-medium text-foreground underline-offset-2 hover:underline"
        aria-label={`Open the ${license.name} license`}
        onClick={() => {
          openExternalUrl(license.url).catch((e) =>
            notifyHostError(e, "Could not open browser")
          )
        }}
      >
        {license.name}
      </button>
      {" · "}
      {license.terms}
    </p>
  )
}

/**
 * A model's license where a panel or list names one model (Refine's upscale model, a
 * ControlNet or style reference download, a Prompt Tools model): the same badge as a
 * catalog card, then the license line. Nothing when it has none.
 */
export function LicenseNote({
  license,
  className,
}: {
  license: ModelLicense | null | undefined
  className?: string
}) {
  if (!license) return null
  return (
    <div className={cn("flex flex-col items-start gap-1", className)}>
      <LicenseBadge license={license} />
      <LicenseLine license={license} className="text-3xs" />
    </div>
  )
}
