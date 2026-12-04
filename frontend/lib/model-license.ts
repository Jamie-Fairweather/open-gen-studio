import type { CommercialUse } from "@/lib/host"

/**
 * The short card badge for a license that isn't plainly fine for commercial use, or null
 * when it is (no badge: most open models would otherwise all carry one).
 */
export function licenseBadgeLabel(use: CommercialUse): string | null {
  switch (use) {
    case "yes":
      return null
    case "no":
      return "Non-commercial"
    case "revenueCap":
      return "Revenue cap"
    case "unclear":
      return "Check license"
  }
}
