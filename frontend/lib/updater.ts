/**
 * App updates for the direct-download (NSIS) build: the launch check, Settings → About's
 * "Check for updates", and the install flow behind the update dialog. Rust decides which
 * builds may update (`get_update_channel`): dev builds, release candidates (install-only test
 * builds) and MSIX installs (the Store updates those) never check. Shared client state, read with `useSyncExternalStore`.
 */

import {
  checkForUpdate,
  downloadUpdate,
  getUpdateBlocker,
  getUpdateChannel,
  installUpdate,
  listSettings,
  onUpdateProgress,
  setSetting,
  type AvailableUpdate,
  type UpdateBlocker,
  type UpdateChannel,
} from "@/lib/host"
import { notify, notifyDismiss } from "@/lib/notify"
import { SETTING_UPDATE_SKIPPED_VERSION } from "@/lib/setting-keys"

/** How long after startup the launch check waits, so it never competes with loading. */
export const LAUNCH_CHECK_DELAY_MS = 10_000

/** How often a waiting install asks again whether the job or download has finished. */
export const BUSY_POLL_MS = 3_000

/** Toast id for "Version X is available", so a second check replaces it. */
export const UPDATE_TOAST_ID = "app-update"

/** What is running that an install would cut short. */
export type UpdateBusy = Exclude<UpdateBlocker, "none">

/**
 * Where the updater is. `askWait`: Install was pressed while a job or download runs, and the
 * dialog asks whether to install after it. `waiting`: the user said yes, so it installs once
 * that finishes. `error.update` is the update a failed download or install was for (null
 * when the check itself failed).
 */
export type UpdaterState =
  | { status: "idle" }
  | { status: "checking" }
  | { status: "upToDate" }
  | { status: "available"; update: AvailableUpdate }
  | { status: "askWait"; update: AvailableUpdate; busy: UpdateBusy }
  | { status: "waiting"; update: AvailableUpdate; busy: UpdateBusy }
  | {
      status: "downloading"
      update: AvailableUpdate
      downloaded: number
      total: number | null
    }
  | { status: "installing"; update: AvailableUpdate }
  | { status: "error"; error: unknown; update: AvailableUpdate | null }

/**
 * The updater's state, whether its dialog is open, and this copy's update channel (null
 * until {@link updateChannel} has asked); a new object on every change.
 */
export type UpdaterSnapshot = {
  state: UpdaterState
  dialogOpen: boolean
  channel: UpdateChannel | null
}

type Listener = () => void

const IDLE: UpdaterSnapshot = {
  state: { status: "idle" },
  dialogOpen: false,
  channel: null,
}

let snapshot: UpdaterSnapshot = IDLE
let channel: Promise<UpdateChannel> | null = null
/** Bumped by every new install attempt or cancel, so an older wait loop stops. */
let generation = 0
const listeners = new Set<Listener>()

function set(next: Partial<UpdaterSnapshot>) {
  snapshot = { ...snapshot, ...next }
  for (const listener of listeners) listener()
}

/** Subscribe to updater changes (for `useSyncExternalStore`). */
export function subscribeUpdater(listener: Listener): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

/** The current updater state and dialog visibility. */
export function getUpdaterSnapshot(): UpdaterSnapshot {
  return snapshot
}

/** Back to a fresh start (tests). */
export function resetUpdater() {
  generation += 1
  channel = null
  snapshot = IDLE
  for (const listener of listeners) listener()
}

/**
 * Where this copy gets its updates, asked once per launch and kept in the snapshot. `dev`
 * when the host can't say, so nothing ever checks by mistake. Never rejects.
 */
export function updateChannel(): Promise<UpdateChannel> {
  channel ??= getUpdateChannel()
    .catch((): UpdateChannel => "dev")
    .then((answer) => {
      set({ channel: answer })
      return answer
    })
  return channel
}

/** The update the current state is about, if any. */
export function stateUpdate(state: UpdaterState): AvailableUpdate | null {
  return "update" in state ? state.update : null
}

/** States where a new check may start (none is busy with an update). */
function canCheck(state: UpdaterState): boolean {
  return (
    state.status === "idle" ||
    state.status === "upToDate" ||
    state.status === "available" ||
    state.status === "error"
  )
}

async function skippedVersion(): Promise<string> {
  try {
    return (await listSettings())[SETTING_UPDATE_SKIPPED_VERSION] ?? ""
  } catch {
    return ""
  }
}

/**
 * Ask the feed for a newer version. `manual` (Settings → About): say "up to date" or the
 * error, and open the dialog when one is found, even a skipped version. Otherwise (the launch
 * check) stay quiet unless there is a version the user hasn't skipped, and then offer it in a
 * toast; a failure is only logged by the host, so being offline never bothers anyone.
 */
export async function checkForUpdates({
  manual,
}: {
  manual: boolean
}): Promise<void> {
  if ((await updateChannel()) !== "direct") return
  if (!canCheck(snapshot.state)) return
  const before = snapshot.state
  set({ state: { status: "checking" } })
  let update: AvailableUpdate | null
  try {
    update = await checkForUpdate()
  } catch (error) {
    set({ state: manual ? { status: "error", error, update: null } : before })
    return
  }
  if (!update) {
    set({ state: manual ? { status: "upToDate" } : { status: "idle" } })
    return
  }
  set({ state: { status: "available", update } })
  if (manual) {
    openUpdateDialog()
    return
  }
  if ((await skippedVersion()) === update.version) return
  notify({
    id: UPDATE_TOAST_ID,
    title: `Version ${update.version} is available`,
    description: "See what's new, then install it when it suits you.",
    type: "info",
    timeout: 0,
    action: { label: "See what's new", onClick: openUpdateDialog },
  })
}

/**
 * Run the launch check once startup has settled ({@link LAUNCH_CHECK_DELAY_MS}). Returns the
 * cancel, for the effect cleanup.
 */
export function scheduleLaunchUpdateCheck(): () => void {
  // checkForUpdates never rejects: the launch check's failures are silent by design.
  const timer = setTimeout(
    () => checkForUpdates({ manual: false }).catch(() => {}),
    LAUNCH_CHECK_DELAY_MS
  )
  return () => clearTimeout(timer)
}

/** Show the update dialog (from the toast or Settings); the toast has done its job. */
export function openUpdateDialog() {
  notifyDismiss(UPDATE_TOAST_ID)
  set({ dialogOpen: true })
}

/**
 * Hide the update dialog. A download or a wait carries on behind it; an install offer stays
 * available in Settings → About.
 */
export function closeUpdateDialog() {
  set({ dialogOpen: false })
}

/** "Skip this version": the launch check won't offer this version again. */
export async function skipUpdate(): Promise<void> {
  const update = stateUpdate(snapshot.state)
  if (!update) return
  set({ state: { status: "idle" }, dialogOpen: false })
  await setSetting(SETTING_UPDATE_SKIPPED_VERSION, update.version)
}

/** "Not now" while asked or waiting: drop the wait and go back to the offer. */
export function cancelUpdateWait() {
  const update = stateUpdate(snapshot.state)
  generation += 1
  if (update) set({ state: { status: "available", update } })
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms))
}

/**
 * Wait until no GPU job or download runs, showing `waiting` meanwhile. False when a newer
 * attempt or a cancel took over.
 */
async function waitUntilIdle(
  update: AvailableUpdate,
  attempt: number
): Promise<boolean> {
  for (;;) {
    const blocker = await getUpdateBlocker()
    if (attempt !== generation) return false
    if (blocker === "none") return true
    set({ state: { status: "waiting", update, busy: blocker } })
    await sleep(BUSY_POLL_MS)
    if (attempt !== generation) return false
  }
}

/**
 * Download (with progress) and verify, wait out any job or download that started meanwhile,
 * write pending session edits (`flush`), then install. On success the app quits and the
 * installer starts the new version.
 */
async function downloadAndInstall(
  update: AvailableUpdate,
  attempt: number,
  flush: () => Promise<void>
): Promise<void> {
  set({
    state: { status: "downloading", update, downloaded: 0, total: null },
  })
  const unlisten = await onUpdateProgress(({ downloaded, total }) => {
    if (attempt !== generation || snapshot.state.status !== "downloading")
      return
    set({ state: { status: "downloading", update, downloaded, total } })
  }).catch(() => null)
  try {
    await downloadUpdate()
  } catch (error) {
    if (attempt === generation)
      set({ state: { status: "error", error, update } })
    return
  } finally {
    unlisten?.()
  }
  try {
    if (!(await waitUntilIdle(update, attempt))) return
    set({ state: { status: "installing", update } })
    await flush()
    await installUpdate()
  } catch (error) {
    if (attempt === generation)
      set({ state: { status: "error", error, update } })
  }
}

/**
 * "Install and restart". With a GPU job or download running it asks first (`askWait`);
 * otherwise it downloads, verifies, writes pending session edits (`flush`) and installs.
 */
export async function startUpdateInstall(
  flush: () => Promise<void>
): Promise<void> {
  const update = stateUpdate(snapshot.state)
  if (!update) return
  const attempt = ++generation
  let blocker: UpdateBlocker
  try {
    blocker = await getUpdateBlocker()
  } catch (error) {
    set({ state: { status: "error", error, update } })
    return
  }
  if (attempt !== generation) return
  if (blocker !== "none") {
    set({ state: { status: "askWait", update, busy: blocker } })
    return
  }
  await downloadAndInstall(update, attempt, flush)
}

/** "Install after it finishes": wait for the job or download, then install. */
export async function installAfterCurrentWork(
  flush: () => Promise<void>
): Promise<void> {
  const update = stateUpdate(snapshot.state)
  if (!update) return
  const attempt = ++generation
  try {
    if (!(await waitUntilIdle(update, attempt))) return
  } catch (error) {
    set({ state: { status: "error", error, update } })
    return
  }
  await downloadAndInstall(update, attempt, flush)
}
