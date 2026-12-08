import type { SettingKey, StudioTab } from "@/lib/host"

/**
 * The app's two modes, switched by the titlebar toggle while Chat mode is on. Chat is the
 * conversation page; Studio is everything else (the Image tab, Tools, Creator).
 */
export type AppMode = "chat" | "studio"

/**
 * The mode the app opens in (`chat` | `studio`), picked during setup and changed in
 * Settings. No row (installs from before Chat) or anything else reads as Studio.
 */
export const SETTING_START_MODE = "start_mode" satisfies SettingKey

/** Where the toggle sends someone switching to Studio before they have used a Studio page. */
export const DEFAULT_STUDIO_PATH = "/image"

/** The Chat page; it shows the thread that was open last. */
export const CHAT_PATH = "/chat"

/** The saved start mode: `chat` only when the setting says so, else Studio. */
export function parseStartMode(raw: string | null | undefined): AppMode {
  return raw?.trim() === "chat" ? "chat" : "studio"
}

/**
 * The mode a tab belongs to, or null for the pages both modes share (Downloads,
 * Settings): those keep the mode the user came from, so the titlebar doesn't change
 * under them.
 */
export function modeOfTab(tab: StudioTab): AppMode | null {
  if (tab === "chat") return "chat"
  if (tab === "downloads" || tab === "settings") return null
  return "studio"
}
