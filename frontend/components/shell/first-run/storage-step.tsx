"use client"

import { useEffect, useState } from "react"
import { FirstRunHostErrorAlert } from "@/components/shell/first-run-error-alert"
import { Button } from "@/components/ui/button"
import {
  beginDataDirMove,
  endDataDirMove,
  relaunchAfterDataDirMove,
} from "@/lib/data-dir-move"
import {
  planStorageConfirm,
  storageChoiceFromInfo,
  storageSpaceSummary,
} from "@/lib/first-run"
import {
  getDataDirInfo,
  getDriveSpace,
  pickDataDir,
  relaunchApp,
  setDataDir,
  type DataDirInfo,
  type DriveSpaceInfo,
} from "@/lib/host"
import { cn } from "@/lib/utils"
import { OptionCard } from "./option-card"
import { FirstRunStepFrame, useStageBusy } from "./step-frame"

/** A failed folder pick or move: what was being done, and the host's error. */
type StorageError = { title: string; error: unknown }

/**
 * Free and total space of the drive holding `path`, once known. Null while it loads or when
 * the OS can't say; the step works the same either way.
 */
function useDriveSpace(path: string | null): DriveSpaceInfo | null {
  const [space, setSpace] = useState<{
    path: string
    info: DriveSpaceInfo
  } | null>(null)
  useEffect(() => {
    if (!path) return
    let cancelled = false
    getDriveSpace(path)
      .then((info) => {
        if (!cancelled) setSpace({ path, info })
      })
      .catch(() => {})
    return () => {
      cancelled = true
    }
  }, [path])
  return space?.path === path ? space.info : null
}

/**
 * Storage step: pick the default or a custom data folder. It starts from where the
 * library lives now (so Back then Continue changes nothing), and moving an existing
 * library shows the blocking move overlay.
 */
export function StorageStep({
  storageInfo,
  onStorageInfo,
  onDone,
  onBack,
}: {
  storageInfo: DataDirInfo | null
  /** The data folder changed; the overlay keeps the fresh info. */
  onStorageInfo: (info: DataDirInfo) => void
  /** The folder is saved (or unchanged): go on. */
  onDone: () => Promise<void>
  onBack?: () => void
}) {
  const stageBusy = useStageBusy()
  // Starts from where the library lives now; the step remounts each time it shows.
  const [initial] = useState(() => storageChoiceFromInfo(storageInfo))
  const [mode, setMode] = useState(initial.mode)
  // Kept while Default is selected, so switching back shows the picked folder.
  const [customPath, setCustomPath] = useState(initial.customPath)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<StorageError | null>(null)
  const defaultPath =
    storageInfo?.defaultPath ??
    storageInfo?.locatorPath ??
    storageInfo?.path ??
    null
  const space = storageSpaceSummary(
    useDriveSpace(mode === "custom" ? customPath : defaultPath)
  )

  async function pickCustom() {
    setMode("custom")
    setError(null)
    try {
      const picked = await pickDataDir()
      if (!picked) return
      setCustomPath(picked)
    } catch (e) {
      setError({
        title: "Could not choose folder",
        error: e,
      })
    }
  }

  async function confirm() {
    // Continue stays disabled in custom mode until a folder is picked.
    if (mode === "custom" && !customPath) return
    const path = mode === "custom" ? customPath : null
    setBusy(true)
    setError(null)
    let moving = false
    try {
      const plan = planStorageConfirm(storageInfo, path)
      // Back then Continue on an unchanged choice must not touch the library.
      if (plan.action === "skip") {
        await onDone()
        return
      }
      // Show the blocking overlay whenever an existing library moves (to Default too).
      if (plan.action === "move") {
        beginDataDirMove("Pausing queue and preparing move…")
        moving = true
      }
      const result = await setDataDir(path)
      const info = await getDataDirInfo().catch(() => null)
      if (info) onStorageInfo(info)
      if (result.needsRestart) {
        await relaunchAfterDataDirMove(result.path, relaunchApp)
        return
      }
      if (moving) {
        endDataDirMove()
        moving = false
      }
      await onDone()
    } catch (e) {
      if (moving) endDataDirMove()
      setError({
        title: "Could not set data folder",
        error: e,
      })
    } finally {
      setBusy(false)
    }
  }

  return (
    <FirstRunStepFrame
      step="storage"
      title="Choose data folder"
      onBack={onBack}
      backDisabled={busy}
      primary={
        <Button
          type="button"
          disabled={busy || stageBusy || (mode === "custom" && !customPath)}
          onClick={() => {
            // confirm shows its own failure.
            confirm().catch(() => {})
          }}
        >
          {busy ? "Saving…" : "Continue"}
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-center text-sm text-muted-foreground">
          AI Models can use tens of gigabytes. Pick a drive with enough free
          space.
          <br />
          Minimum 50GB - Recommended 400GB.
          <br />
          You can change and migrate your data later in Settings.
        </p>
        <div className="flex flex-col gap-2">
          <OptionCard
            selected={mode === "default"}
            disabled={busy}
            onSelect={() => {
              setMode("default")
              setError(null)
            }}
          >
            <span className="font-medium">Default location</span>
            <span className="font-mono text-xs break-all text-muted-foreground">
              {defaultPath ?? "…"}
            </span>
          </OptionCard>
          <OptionCard
            selected={mode === "custom"}
            disabled={busy}
            onSelect={() => {
              // pickCustom shows its own failure.
              pickCustom().catch(() => {})
            }}
          >
            <span className="font-medium">Custom location</span>
            <span className="text-xs break-all text-muted-foreground">
              {customPath ? (
                <span className="font-mono">{customPath}</span>
              ) : (
                "Choose a folder on another drive…"
              )}
            </span>
          </OptionCard>
        </div>
        {space ? (
          <p
            role={space.low ? "alert" : undefined}
            className={cn(
              "text-center text-xs",
              space.low ? "text-destructive" : "text-muted-foreground"
            )}
          >
            {space.text} on this drive.
            {space.low
              ? " That's under the 50GB minimum: free up space or pick another drive."
              : null}
          </p>
        ) : null}
        {error ? (
          <FirstRunHostErrorAlert
            error={error.error}
            fallbackTitle={error.title}
          />
        ) : null}
      </div>
    </FirstRunStepFrame>
  )
}
