import type { SettingKey, StudioTab } from "@/lib/host"

/**
 * The app's two modes, switched by the titlebar toggle while Chat mode is on. Chat is the
 * conversation page; Studio is everything else (the Image tab, Tools, Creator).
 */
export type AppMode = "chat" | "studio"

/**
 * Settings → Start in: `last` opens where the app was left (the mode it was in, on its
 * page), `studio` or `chat` opens in that mode at every launch.
 */
export type StartIn = "last" | AppMode

/**
 * Settings → Start in (`last` | `studio` | `chat`). No row (every install from before it,
 * and every new one: setup never writes it) or anything else reads as `last`.
 */
export const SETTING_START_IN = "start_in" satisfies SettingKey

/**
 * The mode the app was last in (`chat` | `studio`), saved each time it changes, for Start
 * in's "Where I left off". Setup saves the mode it lands in, so its pick decides the first
 * launch after it.
 */
export const SETTING_LAST_MODE = "ui_last_mode" satisfies SettingKey

/** Where the toggle sends someone switching to Studio before they have used a Studio page. */
export const DEFAULT_STUDIO_PATH = "/image"

/** The Chat page; it shows the thread that was open last. */
export const CHAT_PATH = "/chat"

/** The saved Start in: `studio` or `chat` when the setting says so, else `last`. */
export function parseStartIn(raw: string | null | undefined): StartIn {
  const value = raw?.trim()
  return value === "studio" || value === "chat" ? value : "last"
}

/** The saved last mode: `chat` only when the setting says so, else Studio. */
export function parseLastMode(raw: string | null | undefined): AppMode {
  return raw?.trim() === "chat" ? "chat" : "studio"
}

/** What decides the mode a launch opens in. */
export type LaunchModeInput = {
  /** Chat mode's flag (`chatEnabled`). */
  chatOn: boolean
  /** Setup is done; until then the wizard covers the app and lands where it was asked. */
  setupDone: boolean
  /** The saved Start in (`SETTING_START_IN`). */
  startIn: string | null | undefined
  /** The saved last mode (`SETTING_LAST_MODE`). */
  lastMode: string | null | undefined
}

/**
 * The mode a launch opens in: Studio while Chat is off or setup isn't done; else the mode
 * Start in forces, or, for "Where I left off", the mode the app was last in (Studio when
 * none was saved, as on installs from before Chat).
 */
export function launchMode({
  chatOn,
  setupDone,
  startIn,
  lastMode,
}: LaunchModeInput): AppMode {
  if (!chatOn || !setupDone) return "studio"
  const forced = parseStartIn(startIn)
  return forced === "last" ? parseLastMode(lastMode) : forced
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
