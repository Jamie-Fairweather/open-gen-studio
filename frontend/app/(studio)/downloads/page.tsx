"use client"

import { useState } from "react"
import { TriangleAlertIcon } from "lucide-react"
import { DownloadsPanel } from "@/components/libraries"
import { friendlyInstallStatus } from "@/components/libraries/download-progress"
import { useStudioStore } from "@/components/studio/store"
import {
  Alert,
  AlertAction,
  AlertDescription,
  AlertTitle,
} from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { providersMissingKeys } from "@/lib/download-snapshot"
import type { ModelProvider } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notifyError } from "@/lib/notify"

const KEYS_WARNING_DISMISS = "downloads_provider_keys_warning_dismissed"

const PROVIDER_NAMES: Record<ModelProvider, string> = {
  huggingFace: "Hugging Face",
  civitAi: "CivitAI",
  direct: "",
}

function readKeysWarningDismissed() {
  try {
    return localStorage.getItem(KEYS_WARNING_DISMISS) === "1"
  } catch {
    return false
  }
}

export default function DownloadsStudioPage() {
  const downloadSnapshot = useStudioStore((s) => s.downloadSnapshot)
  const downloadSpeedBps = useStudioStore((s) => s.downloadSpeedBps)
  const downloadStalled = useStudioStore((s) => s.downloadStalled)
  const runtimeMessage = useStudioStore((s) => s.runtimeMessage)
  const hasHfToken = useStudioStore((s) => s.hasHfToken)
  const hasCivitaiToken = useStudioStore((s) => s.hasCivitaiToken)
  const pauseDownload = useStudioStore((s) => s.pauseDownload)
  const resumeDownload = useStudioStore((s) => s.resumeDownload)
  const cancelDownload = useStudioStore((s) => s.cancelDownload)
  const retryDownload = useStudioStore((s) => s.retryDownload)
  const clearDownloadHistory = useStudioStore((s) => s.clearDownloadHistory)
  const navigateTab = useStudioStore((s) => s.navigateTab)
  const [keysWarningDismissed, setKeysWarningDismissed] = useState(
    readKeysWarningDismissed
  )

  const active = downloadSnapshot.active
  const activeDetail =
    active?.kind === "runtime" &&
    active.steps.some(
      (s) =>
        (s.status === "running" || s.status === "paused") &&
        s.stepKind !== "http"
    )
      ? friendlyInstallStatus(runtimeMessage)
      : null

  // Only when a download in the queue comes from a host the app has no key for: someone
  // who skipped CivitAI isn't asked until they queue something from CivitAI.
  const missingKeys = providersMissingKeys(downloadSnapshot, {
    huggingFace: hasHfToken,
    civitAi: hasCivitaiToken,
  }).map((p) => PROVIDER_NAMES[p])
  const showKeyWarning = missingKeys.length > 0 && !keysWarningDismissed
  const keyNames = missingKeys.join(" and ")

  const dismissKeysWarning = () => {
    try {
      localStorage.setItem(KEYS_WARNING_DISMISS, "1")
    } catch {
      // ignore
    }
    setKeysWarningDismissed(true)
  }

  return (
    <div className="absolute inset-0 flex flex-col">
      <DownloadsPanel
        snapshot={downloadSnapshot}
        speedBps={downloadSpeedBps}
        stalled={downloadStalled}
        activeDetail={activeDetail}
        banner={
          showKeyWarning ? (
            <Alert variant="warning" className="mb-4 shrink-0">
              <TriangleAlertIcon />
              <AlertTitle>
                Add your {keyNames} {missingKeys.length > 1 ? "keys" : "key"}{" "}
                for faster downloads
              </AlertTitle>
              <AlertDescription>
                A download in your queue comes from {keyNames}, which slows down
                or refuses downloads without a key. Add yours in Settings to
                unlock full speed.
              </AlertDescription>
              <AlertAction>
                <Button
                  type="button"
                  size="xs"
                  variant="ghost"
                  onClick={dismissKeysWarning}
                >
                  Don&apos;t tell me again
                </Button>
                <Button
                  type="button"
                  size="xs"
                  onClick={() => navigateTab("settings")}
                >
                  Open Settings
                </Button>
              </AlertAction>
            </Alert>
          ) : null
        }
        onPause={(jobId) => {
          void pauseDownload(jobId).catch((e) =>
            notifyError(
              e instanceof Error ? e.message : String(e),
              "Could not pause"
            )
          )
        }}
        onResume={(jobId) => {
          void resumeDownload(jobId).catch((e) =>
            notifyError(
              e instanceof Error ? e.message : String(e),
              "Could not resume"
            )
          )
        }}
        onCancel={(jobId) => {
          void cancelDownload(jobId).catch((e) =>
            notifyError(
              e instanceof Error ? e.message : String(e),
              "Could not cancel"
            )
          )
        }}
        onRetry={(job) => {
          void retryDownload(job).catch((e) =>
            notifyHostError(e, "Could not retry")
          )
        }}
        onClearHistory={() => {
          void clearDownloadHistory().catch((e) =>
            notifyHostError(e, "Could not clear history")
          )
        }}
      />
    </div>
  )
}
