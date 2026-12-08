import {
  DownloadIcon,
  PenLineIcon,
  SettingsIcon,
  WrenchIcon,
  type LucideIcon,
} from "lucide-react"
import { modeOfTab, type AppMode } from "@/lib/app-mode"
import { chatEnabled } from "@/lib/chat/flag"
import type { MediaCategory, StudioTab } from "@/lib/host"

/**
 * Media tabs in the titlebar, one per kind the studio can make. Only images so far: the
 * host refuses to generate from a video or audio Blueprint (`recipe::check_makes_images`),
 * so Video and Audio get a tab (and a route under `app/(studio)`) once they can generate.
 */
export const MEDIA_TABS: { id: MediaCategory; label: string }[] = [
  { id: "image", label: "Image" },
]

/**
 * Chat mode's page, and the first tab of Chat mode's nav (where Studio has Image), so
 * Downloads and Settings, which keep Chat mode, have a way back to it. It opens the
 * thread that was open last. Studio's nav has no Chat tab: the titlebar's Chat | Studio
 * toggle opens it there. Only while Chat is on (`chatEnabled`, see `tabFromPath`).
 */
export const CHAT_TAB: { id: StudioTab; label: string } = {
  id: "chat",
  label: "Chat",
}

/** Tool and library tabs, shown as icon buttons after the media tabs. */
export const UTILITY_TABS: {
  id: StudioTab
  label: string
  icon: LucideIcon
}[] = [
  { id: "tools", label: "Tools", icon: WrenchIcon },
  { id: "creator", label: "Creator", icon: PenLineIcon },
  { id: "downloads", label: "Downloads", icon: DownloadIcon },
]

/** The gear at the end of the titlebar nav. */
export const SETTINGS_TAB: {
  id: StudioTab
  label: string
  icon: LucideIcon
} = { id: "settings", label: "Settings", icon: SettingsIcon }

/**
 * Every tab the studio has, Chat included whatever its flag says: for looking up a tab's
 * label. What the nav shows and where a path lands go through `titlebarTabs` and
 * `tabFromPath`.
 */
export const STUDIO_TABS: { id: StudioTab; label: string }[] = [
  CHAT_TAB,
  ...MEDIA_TABS,
  ...UTILITY_TABS,
  SETTINGS_TAB,
]

/**
 * What the titlebar nav shows in `mode`: `pages`, the text tabs, then the `utility`
 * icons. Studio has the media tabs and every icon (Tools, Creator, Downloads); Chat has
 * its own page (Chat) and only the icons both modes share (Downloads). Settings, the
 * gear at the end, shows in both.
 */
export function titlebarTabs(mode: AppMode): {
  pages: { id: StudioTab; label: string }[]
  utility: typeof UTILITY_TABS
} {
  if (mode === "studio") return { pages: MEDIA_TABS, utility: UTILITY_TABS }
  return {
    pages: [CHAT_TAB],
    utility: UTILITY_TABS.filter((tab) => modeOfTab(tab.id) === null),
  }
}

/**
 * First path segment to a StudioTab; unknown or empty routes, kinds with no tab, and
 * `/chat` while Chat is off land on Image.
 */
export function tabFromPath(
  pathname: string,
  chat: boolean = chatEnabled()
): StudioTab {
  const seg = pathname.split("/").filter(Boolean)[0]
  if (seg === CHAT_TAB.id && !chat) return "image"
  return STUDIO_TABS.find((tab) => tab.id === seg)?.id ?? "image"
}
