import {
  DownloadIcon,
  PenLineIcon,
  SettingsIcon,
  WrenchIcon,
  type LucideIcon,
} from "lucide-react"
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
 * Chat mode's tab. It leads the titlebar nav, before Image, but only while Chat is on
 * (`chatEnabled`): see `navTabs` and `tabFromPath`.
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
 * label. What the nav shows and where a path lands go through `navTabs` and `tabFromPath`.
 */
export const STUDIO_TABS: { id: StudioTab; label: string }[] = [
  CHAT_TAB,
  ...MEDIA_TABS,
  ...UTILITY_TABS,
  SETTINGS_TAB,
]

/**
 * The text tabs that lead the titlebar nav: Chat first while `chat` is on, then the media
 * tabs. `chat` defaults to the flag; a component passes the value it rendered with.
 */
export function navTabs(
  chat: boolean = chatEnabled()
): { id: StudioTab; label: string }[] {
  return chat ? [CHAT_TAB, ...MEDIA_TABS] : MEDIA_TABS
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
