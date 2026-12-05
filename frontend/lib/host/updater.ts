import { commands } from "@/lib/generated/bindings"
import type {
  AvailableUpdate,
  UpdateBlocker,
  UpdateChannel,
} from "@/lib/generated/bindings"

/**
 * Where this copy gets its updates via `get_update_channel`. Only `direct` (a release NSIS
 * install) checks the feed: the Store updates MSIX installs, and dev builds never update.
 */
export async function getUpdateChannel(): Promise<UpdateChannel> {
  return commands.getUpdateChannel()
}

/** What a running GPU job or download means for installing now, via `get_update_blocker`. */
export async function getUpdateBlocker(): Promise<UpdateBlocker> {
  return commands.getUpdateBlocker()
}

/**
 * Ask the update feed for a newer version via `check_for_update`; null when this is the
 * newest. Throws a plain message when the feed can't be read (or this build doesn't check).
 */
export async function checkForUpdate(): Promise<AvailableUpdate | null> {
  return commands.checkForUpdate()
}

/**
 * Download the update the last check found and verify its signature via `download_update`.
 * Progress arrives on `updater://progress` (`onUpdateProgress`).
 */
export async function downloadUpdate(): Promise<void> {
  await commands.downloadUpdate()
}

/**
 * Run the downloaded installer via `install_update`. On success the app quits (the installer
 * starts the new version), so write anything pending first. Refused while a GPU job or
 * download runs.
 */
export async function installUpdate(): Promise<void> {
  await commands.installUpdate()
}
