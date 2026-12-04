import {
  DownloadIcon,
  PenLineIcon,
  SettingsIcon,
  WrenchIcon,
  type LucideIcon,
} from "lucide-react"
import type { MediaCategory, StudioTab } from "@/lib/host"

/**
 * Media tabs in the titlebar, one per kind the studio can make. Only images so far: the
 * host refuses to generate from a video or audio Blueprint (`recipe::check_makes_images`),
 * so Video and Audio get a tab (and a route under `app/(studio)`) once they can generate.
 */
export const MEDIA_TABS: { id: MediaCategory; label: string }[] = [
  { id: "image", label: "Image" },
]

export const UTILITY_TABS: {
  id: StudioTab
  label: string
  icon: LucideIcon
}[] = [
  { id: "tools", label: "Tools", icon: WrenchIcon },
  { id: "creator", label: "Creator", icon: PenLineIcon },
  { id: "downloads", label: "Downloads", icon: DownloadIcon },
]

export const SETTINGS_TAB: {
  id: StudioTab
  label: string
  icon: LucideIcon
} = { id: "settings", label: "Settings", icon: SettingsIcon }

export const STUDIO_TABS: { id: StudioTab; label: string }[] = [
  ...MEDIA_TABS,
  ...UTILITY_TABS,
  SETTINGS_TAB,
]

/** First path segment to a StudioTab; unknown or empty routes, and kinds with no tab, land on Image. */
export function tabFromPath(pathname: string): StudioTab {
  const seg = pathname.split("/").filter(Boolean)[0]
  return STUDIO_TABS.find((tab) => tab.id === seg)?.id ?? "image"
}
