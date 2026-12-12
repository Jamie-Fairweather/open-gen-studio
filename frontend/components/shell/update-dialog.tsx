"use client"

import { useSyncExternalStore } from "react"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogPanel,
  DialogPopup,
  DialogTitle,
} from "@/components/ui/dialog"
import {
  Progress,
  ProgressIndicator,
  ProgressTrack,
} from "@/components/ui/progress"
import { Spinner } from "@/components/ui/spinner"
import { HostErrorDetails } from "@/components/shell/host-error-details"
import { flushBeforeExit } from "@/components/studio/bootstrap/close-flush"
import { explainError } from "@/lib/explain-error"
import { formatBytes } from "@/lib/format"
import { notifyHostError } from "@/lib/host-error"
import type { AvailableUpdate } from "@/lib/host"
import {
  cancelUpdateWait,
  closeUpdateDialog,
  getUpdaterSnapshot,
  installAfterCurrentWork,
  skipUpdate,
  startUpdateInstall,
  stateUpdate,
  subscribeUpdater,
  type UpdateBusy,
  type UpdaterState,
} from "@/lib/updater"

/** What is running, as the dialog names it. */
const BUSY_NAME: Record<UpdateBusy, string> = {
  gpuJob: "job",
  download: "download",
}

// The install actions never reject: a failure shows in the dialog as the `error` state.
const install = () => {
  startUpdateInstall(flushBeforeExit).catch(() => {})
}
const installAfter = () => {
  installAfterCurrentWork(flushBeforeExit).catch(() => {})
}

function skip() {
  skipUpdate().catch((e) => notifyHostError(e, "Couldn't skip this version"))
}

/** The release notes, as plain text in a scrolling box. */
function ReleaseNotes({ update }: { update: AvailableUpdate }) {
  if (!update.notes) {
    return (
      <p className="text-sm text-muted-foreground">
        This release has no notes.
      </p>
    )
  }
  return (
    <section aria-labelledby="update-notes-heading">
      <p id="update-notes-heading" className="text-xs font-medium">
        What&apos;s new
      </p>
      <div className="mt-2 rounded-lg border bg-muted/40 p-3 text-xs whitespace-pre-wrap text-muted-foreground select-text">
        {update.notes}
      </div>
    </section>
  )
}

function DownloadProgress({
  downloaded,
  total,
}: {
  downloaded: number
  total: number | null
}) {
  const label = total
    ? `${formatBytes(downloaded)} of ${formatBytes(total)}`
    : formatBytes(downloaded)
  return (
    <div className="flex flex-col gap-2">
      <Progress
        value={total ? Math.min(downloaded, total) : null}
        max={total ?? 100}
        aria-label="Update download"
        getAriaValueText={() => label}
        className="gap-0"
      >
        <ProgressTrack>
          <ProgressIndicator className="rounded-full" />
        </ProgressTrack>
      </Progress>
      <p className="text-xs text-muted-foreground tabular-nums">
        Downloading… {label}
      </p>
    </div>
  )
}

/** The dialog's body and buttons for one state. */
function UpdateBody({
  state,
  update,
}: {
  state: UpdaterState
  update: AvailableUpdate
}) {
  switch (state.status) {
    case "askWait":
      return (
        <>
          <DialogPanel>
            <p className="text-sm">
              A {BUSY_NAME[state.busy]} is running. Installing restarts the app,
              which would stop it. Install after the current{" "}
              {BUSY_NAME[state.busy]}?
            </p>
          </DialogPanel>
          <DialogFooter>
            <Button variant="outline" onClick={cancelUpdateWait}>
              Not now
            </Button>
            <Button onClick={installAfter}>
              Install after the {BUSY_NAME[state.busy]}
            </Button>
          </DialogFooter>
        </>
      )
    case "waiting":
      return (
        <>
          <DialogPanel>
            <p className="flex items-center gap-2 text-sm" role="status">
              <Spinner className="size-4" aria-hidden />
              Waiting for the current {BUSY_NAME[state.busy]} to finish. The
              update installs right after.
            </p>
          </DialogPanel>
          <DialogFooter>
            <Button variant="outline" onClick={cancelUpdateWait}>
              Don&apos;t wait
            </Button>
            <Button variant="outline" onClick={closeUpdateDialog}>
              Hide
            </Button>
          </DialogFooter>
        </>
      )
    case "downloading":
      return (
        <>
          <DialogPanel>
            <DownloadProgress
              downloaded={state.downloaded}
              total={state.total}
            />
          </DialogPanel>
          <DialogFooter>
            <Button variant="outline" onClick={closeUpdateDialog}>
              Hide
            </Button>
          </DialogFooter>
        </>
      )
    case "installing":
      return (
        <DialogPanel>
          <p className="flex items-center gap-2 text-sm" role="status">
            <Spinner className="size-4" aria-hidden />
            Installing. Open Gen Studio closes now and opens again in version{" "}
            {update.version}.
          </p>
        </DialogPanel>
      )
    case "error":
      return (
        <>
          <DialogPanel>
            <HostErrorDetails
              error={explainError(state.error, "Update failed")}
            />
          </DialogPanel>
          <DialogFooter>
            <Button variant="outline" onClick={closeUpdateDialog}>
              Later
            </Button>
            <Button onClick={install}>Try again</Button>
          </DialogFooter>
        </>
      )
    default:
      return (
        <>
          <DialogPanel>
            <ReleaseNotes update={update} />
          </DialogPanel>
          <DialogFooter>
            <Button variant="ghost" className="sm:me-auto" onClick={skip}>
              Skip this version
            </Button>
            <Button variant="outline" onClick={closeUpdateDialog}>
              Later
            </Button>
            <Button onClick={install}>Install and restart</Button>
          </DialogFooter>
        </>
      )
  }
}

/**
 * The app update dialog: what's new, Install and restart, and how the install is going
 * (waiting for a job, downloading, installing, or what failed). Opened from the "Version X is
 * available" toast or Settings → About. Mounted once, in the root layout.
 */
export function UpdateDialog() {
  const { state, dialogOpen } = useSyncExternalStore(
    subscribeUpdater,
    getUpdaterSnapshot,
    getUpdaterSnapshot
  )
  const update = stateUpdate(state)
  return (
    <Dialog
      open={dialogOpen && update !== null}
      onOpenChange={(next) => {
        if (!next) closeUpdateDialog()
      }}
    >
      {update ? (
        <DialogPopup>
          <DialogHeader>
            <DialogTitle>Version {update.version} is available</DialogTitle>
            <DialogDescription>
              You have version {update.currentVersion}.
            </DialogDescription>
          </DialogHeader>
          <UpdateBody state={state} update={update} />
        </DialogPopup>
      ) : null}
    </Dialog>
  )
}
