"use client"

import { useState } from "react"
import { OnboardingErrorAlert } from "@/components/shell/onboarding-error-alert"
import { Button } from "@/components/ui/button"
import {
  beginDataDirMove,
  endDataDirMove,
  relaunchAfterDataDirMove,
} from "@/lib/data-dir-move"
import { planStorageConfirm, storageChoiceFromInfo } from "@/lib/first-run"
import {
  getDataDirInfo,
  pickDataDir,
  relaunchApp,
  setDataDir,
  type DataDirInfo,
} from "@/lib/host"
import { OptionCard } from "./option-card"
import { OnboardingStepFrame, useStageBusy } from "./step-frame"

type StorageError = { title: string; description: string }

function errorMessage(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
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
        description: errorMessage(e),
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
        description: errorMessage(e),
      })
    } finally {
      setBusy(false)
    }
  }

  return (
    <OnboardingStepFrame
      step="storage"
      title="Choose data folder"
      onBack={onBack}
      backDisabled={busy}
      primary={
        <Button
          type="button"
          disabled={busy || stageBusy || (mode === "custom" && !customPath)}
          onClick={() => void confirm()}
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
              {storageInfo?.defaultPath ??
                storageInfo?.locatorPath ??
                storageInfo?.path ??
                "…"}
            </span>
          </OptionCard>
          <OptionCard
            selected={mode === "custom"}
            disabled={busy}
            onSelect={() => void pickCustom()}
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
        {error ? (
          <OnboardingErrorAlert
            title={error.title}
            description={error.description}
          />
        ) : null}
      </div>
    </OnboardingStepFrame>
  )
}
