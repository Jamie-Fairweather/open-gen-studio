import { commands } from "@/lib/generated/bindings"
import type {
  ComfyStatus,
  ComfyUpdateCheck,
  GpuInfo,
  ModelLicense,
  ModelProvider,
  RuntimeInstall,
  RuntimePinsStatus,
  SystemSpecs,
} from "./types"

/** True when running inside the Tauri webview (`__TAURI__` / `__TAURI_INTERNALS__`). */
export function isTauri(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  )
}

/** Persisted app settings map via `list_settings`. */
export async function listSettings(): Promise<Record<string, string>> {
  return commands.listSettings()
}

/**
 * A setting the screens may write. Rust owns the list: other keys (tokens, the backend's own
 * rows) are refused, and the value is stored trimmed.
 */
export type SettingKey = import("@/lib/generated/bindings").SettingKey

/** Write one settings key via `set_setting` (the value is stored trimmed). */
export async function setSetting(
  key: SettingKey,
  value: string
): Promise<void> {
  await commands.setSetting(key, value)
}

/** ComfyUI start-up options from Settings: Low-VRAM mode, which GPU, no embedded prompt. */
export type LaunchOptions = import("@/lib/generated/bindings").LaunchOptions
/** Saved launch options, the running ComfyUI's, and whether it needs a restart for them. */
export type ComfyLaunchState =
  import("@/lib/generated/bindings").ComfyLaunchState

/** Saved and running ComfyUI launch options via `comfy_launch_options`. */
export async function comfyLaunchOptions(): Promise<ComfyLaunchState> {
  return commands.comfyLaunchOptions()
}

/**
 * Save the ComfyUI launch options via `set_comfy_launch_options`. A running ComfyUI restarts
 * with them before the next GPU job; the returned state says whether it still runs the old ones.
 */
export async function setComfyLaunchOptions(
  options: LaunchOptions
): Promise<ComfyLaunchState> {
  return commands.setComfyLaunchOptions(options)
}

/** Which provider tokens are present; never includes the secrets. */
export type ProviderTokenStatus =
  import("@/lib/generated/bindings").ProviderTokenStatus

/** Whether the provider confirmed a token as it was saved (`unverified`: it couldn't be asked). */
export type TokenSaveCheck = import("@/lib/generated/bindings").TokenSaveCheck
/** Whether the token downloads use can fetch a gated Hugging Face file. */
export type HfAccess = import("@/lib/generated/bindings").HfAccess

/**
 * Check a provider API token with the provider, then persist it via `set_provider_token`.
 * Throws (and saves nothing) when the provider refuses the token.
 */
export async function setProviderToken(
  provider: ModelProvider,
  value: string
): Promise<TokenSaveCheck> {
  return commands.setProviderToken(provider, value)
}

/** Per Hugging Face file URL (same order), whether downloads could fetch it now. */
export async function checkHfAccess(urls: string[]): Promise<HfAccess[]> {
  if (urls.length === 0) return []
  return commands.checkHfAccess(urls)
}

/**
 * The license of the image safety check's classifier (it installs with Official
 * Blueprints and is never picked anywhere, so Settings > About lists it).
 */
export async function getImageCheckLicense(): Promise<ModelLicense> {
  return commands.getImageCheckLicense()
}

/** Forget a stored provider token via `clear_provider_token`. */
export async function clearProviderToken(
  provider: ModelProvider
): Promise<void> {
  await commands.clearProviderToken(provider)
}

/** Which provider tokens are present (not the secrets) via `provider_token_status`. */
export async function providerTokenStatus(): Promise<ProviderTokenStatus> {
  return commands.providerTokenStatus()
}

/** Detect the active GPU via `detect_gpu`. */
export async function detectGpu(): Promise<GpuInfo> {
  return commands.detectGpu()
}

/** RAM + VRAM snapshot for first-run hardware gating via `get_system_specs`. */
export async function getSystemSpecs(): Promise<SystemSpecs> {
  return commands.getSystemSpecs()
}

/** Installed runtime records via `list_runtimes`. */
export async function listRuntimes(): Promise<RuntimeInstall[]> {
  return commands.listRuntimes()
}

/** Force-reinstall pinned portable ComfyUI via `install_comfyui` (Download Manager). */
export async function installComfyui(): Promise<RuntimeInstall> {
  return commands.installComfyui()
}

/**
 * Start ComfyUI via `start_comfyui`. Resolves as soon as it is marked "starting": the checks,
 * spawn and health wait run in the background, and a failure there arrives as a
 * `runtimes://progress` error plus `lastStartError` on the row, not as a rejection.
 */
export async function startComfyui(): Promise<RuntimeInstall> {
  return commands.startComfyui()
}

/** Stop the managed ComfyUI process via `stop_comfyui`. */
export async function stopComfyui(): Promise<RuntimeInstall> {
  return commands.stopComfyui()
}

/** Reveal ComfyUI's log in the OS file manager via `reveal_comfyui_log`; returns its path. */
export async function revealComfyuiLog(): Promise<string> {
  return commands.revealComfyuiLog()
}

/** Live ComfyUI health / port via `comfyui_status`. */
export async function comfyuiStatus(): Promise<ComfyStatus> {
  return commands.comfyuiStatus()
}

/** Expected vs installed pins for ComfyUI + managed custom nodes. */
export async function runtimePinsStatus(): Promise<RuntimePinsStatus> {
  return commands.runtimePinsStatus()
}

/**
 * Whether a ComfyUI update is waiting for the user's go-ahead via `comfyui_update_check`.
 * Launch never replaces a working ComfyUI by itself; the screens ask with this first.
 */
export async function comfyuiUpdateCheck(): Promise<ComfyUpdateCheck> {
  return commands.comfyuiUpdateCheck()
}

/** Open an http(s) URL in the system default browser (Tauri webview blocks window.open). */
export async function openExternalUrl(url: string): Promise<void> {
  if (!isTauri()) {
    window.open(url, "_blank", "noopener,noreferrer")
    return
  }
  await commands.openExternalUrl(url)
}

/** Current data-directory path and whether a move is in flight. */
export type DataDirInfo = import("@/lib/generated/bindings").DataDirInfo
/** Outcome of `set_data_dir` — may start a move rather than finishing immediately. */
export type SetDataDirResult =
  import("@/lib/generated/bindings").SetDataDirResult

/** Current data-directory path and move state via `get_data_dir_info`. */
export async function getDataDirInfo(): Promise<DataDirInfo> {
  return commands.getDataDirInfo()
}

/** Free and total bytes on the drive holding `path` (null where the OS can't say). */
export async function getDriveSpace(
  path: string
): Promise<import("@/lib/generated/bindings").DriveSpaceInfo> {
  return commands.getDriveSpace(path)
}

/** Native folder picker for a new data directory via `pick_data_dir`. */
export async function pickDataDir(): Promise<string | null> {
  return commands.pickDataDir()
}

/** Whether a data-directory move is in flight via `is_data_dir_moving`. */
export async function isDataDirMoving(): Promise<boolean> {
  return commands.isDataDirMoving()
}

/** Switch or reset the data directory via `set_data_dir`; may start a move. */
export async function setDataDir(
  path: string | null
): Promise<SetDataDirResult> {
  return commands.setDataDir(path)
}

/** Open the data directory in the OS file manager via `open_data_dir`. */
export async function openDataDir(): Promise<string> {
  return commands.openDataDir()
}

/** Open the app's rotating log files in the OS file manager via `open_logs_dir`; returns the folder path. */
export async function openLogsDir(): Promise<string> {
  return commands.openLogsDir()
}

/** Plain-text bug-report block via `collect_diagnostics`: build, OS, GPU, ComfyUI state, log tails. */
export async function collectDiagnostics(): Promise<string> {
  return commands.collectDiagnostics()
}

/** Restart the desktop app via `relaunch_app`. */
export async function relaunchApp(): Promise<void> {
  await commands.relaunchApp()
}

/**
 * Open Windows 11's Snap Layouts flyout for the window via `show_snap_layouts`, as resting
 * on a native maximize button does. Does nothing before Windows 11.
 */
export async function showSnapLayouts(): Promise<void> {
  await commands.showSnapLayouts()
}
