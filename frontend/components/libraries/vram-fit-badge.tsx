"use client"

import { CheckIcon, TriangleAlertIcon } from "lucide-react"
import { Badge } from "@/components/ui/badge"
import { VRAM_FIT_LABEL, type VramFit } from "@/lib/hardware-fit"
import { cn } from "@/lib/utils"

/**
 * "Fits your GPU" / "Needs more VRAM" badge for a Blueprint card. Renders nothing when the
 * fit is unknown (no detected VRAM, or the manifest gives no minimum).
 */
export function VramFitBadge({
  fit,
  className,
}: {
  fit: VramFit | null
  className?: string
}) {
  if (!fit) return null
  return (
    <Badge
      variant={fit === "fits" ? "success" : "warning"}
      className={cn("rounded-md text-[10px]", className)}
    >
      {fit === "fits" ? (
        <CheckIcon className="size-3" aria-hidden />
      ) : (
        <TriangleAlertIcon className="size-3" aria-hidden />
      )}
      {VRAM_FIT_LABEL[fit]}
    </Badge>
  )
}
