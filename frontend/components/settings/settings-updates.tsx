"use client"

import { RefreshCwIcon } from "lucide-react"
import { useEffect, useSyncExternalStore } from "react"
import { Button } from "@/components/ui/button"
import { HostErrorDetails } from "@/components/shell/host-error-details"
import { explainError } from "@/lib/explain-error"
import type { UpdateChannel } from "@/lib/host"
import {
  checkForUpdates,
  getUpdaterSnapshot,
  openUpdateDialog,
  stateUpdate,
  subscribeUpdater,
  updateChannel,
} from "@/lib/updater"

/** Why a build that never checks doesn't, in the user's words. */
const NO_CHECK_TEXT: Record<Exclude<UpdateChannel, "direct">, string> = {
  store: "The Microsoft Store keeps this copy up to date.",
  dev: "This is a dev build, so it doesn't check for updates.",
  prerelease:
    "This is a test build (a release candidate), so it doesn't check for updates. Install newer test builds from the GitHub releases page.",
}

// Never rejects: a failed check shows in place as the `error` state.
const check = () => {
  checkForUpdates({ manual: true }).catch(() => {})
}

/**
 * Settings → About's updates line. A direct-download install gets "Check for updates" and
 * what it found; a Store install, a release candidate or a dev build says why it doesn't
 * check.
 */
export function SettingsUpdates() {
  const { state, channel } = useSyncExternalStore(
    subscribeUpdater,
    getUpdaterSnapshot,
    getUpdaterSnapshot
  )

  // Never rejects (it answers `dev` when the host can't say); the answer lands in the snapshot.
  useEffect(() => {
    updateChannel().catch(() => {})
  }, [])

  if (channel === null) return null
  if (channel !== "direct") {
    return (
      <p className="mt-2 text-xs text-muted-foreground">
        {NO_CHECK_TEXT[channel]}
      </p>
    )
  }

  const update = stateUpdate(state)
  return (
    <div className="mt-3 flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          loading={state.status === "checking"}
          disabled={update !== null && state.status !== "available"}
          onClick={check}
        >
          <RefreshCwIcon />
          Check for updates
        </Button>
        <p className="text-xs text-muted-foreground" role="status">
          {state.status === "upToDate" ? "You have the newest version." : null}
          {update ? `Version ${update.version} is available.` : null}
        </p>
        {update ? (
          <Button
            type="button"
            size="sm"
            variant="ghost"
            onClick={openUpdateDialog}
          >
            See what&apos;s new
          </Button>
        ) : null}
      </div>
      {state.status === "error" && !update ? (
        <HostErrorDetails
          error={explainError(state.error, "Couldn't check for updates")}
        />
      ) : null}
    </div>
  )
}
