"use client"

import { CopyIcon } from "lucide-react"
import { useState } from "react"
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { WithTooltip } from "@/components/ui/tooltip"
import { copyText } from "@/lib/clipboard"
import {
  comfyStatus,
  comfyUpdateNote,
  extensionState,
  pinVersion,
} from "@/lib/comfy-pin"
import type { RuntimeInstall, RuntimePinsStatus } from "@/lib/host"

/** Settings card props: Comfy install / start / stop. */
export type SettingsComfyCardProps = {
  comfy: RuntimeInstall | null | undefined
  comfyHealthy: boolean
  runtimeMessage: string | null
  runtimeBusy: boolean
  pins: RuntimePinsStatus | null
  /** Generate / Prompt Tools jobs running or waiting for the GPU. */
  activeJobCount?: number
  onInstallComfy: () => void
  onStartComfy: () => void
  onStopComfy: () => void
}

/** "1 job is" / "2 jobs are". */
function jobsAre(count: number): string {
  return count === 1 ? "1 job is" : `${count} jobs are`
}

/**
 * ComfyUI status, version, folder and extensions in plain words. Start, stop and reinstall
 * are callbacks — not owned here — and Reinstall asks first.
 */
export function SettingsComfyCard({
  comfy,
  comfyHealthy,
  runtimeMessage,
  runtimeBusy,
  pins,
  activeJobCount = 0,
  onInstallComfy,
  onStartComfy,
  onStopComfy,
}: SettingsComfyCardProps) {
  const [confirmReinstall, setConfirmReinstall] = useState(false)
  const installed = comfy?.installState === "installed"
  const status = comfyStatus(comfy, comfyHealthy)
  const version =
    pinVersion(pins?.comfy.installed) ??
    (installed ? pinVersion(comfy?.version) : null)
  const updateNote = comfyUpdateNote(pins?.comfy)
  const folder = comfy?.installPath || null
  const extensions = pins?.nodes ?? []

  return (
    <div className="rounded-xl border p-4">
      <div className="flex items-center justify-between gap-2">
        <p className="font-medium">ComfyUI</p>
        <Badge variant={status.tone}>{status.label}</Badge>
      </div>
      <p className="mt-1 text-xs text-muted-foreground">
        The engine that makes your images. The app installs it and keeps it at
        the version it was tested with.
      </p>
      {/* Selectable: these details (version, folder) end up in bug reports. */}
      <dl className="mt-3 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-xs select-text">
        <dt className="text-muted-foreground">Version</dt>
        <dd>
          {version ?? "Not installed"}
          {updateNote ? (
            <span className="block text-warning-foreground">{updateNote}</span>
          ) : null}
        </dd>
        <dt className="text-muted-foreground">Folder</dt>
        <dd className="flex min-w-0 items-start gap-1.5">
          {folder ? (
            <>
              <span className="min-w-0 font-mono break-all">{folder}</span>
              <WithTooltip label="Copy folder path">
                <Button
                  type="button"
                  size="icon-xs"
                  variant="ghost"
                  className="-my-1 size-6 shrink-0"
                  aria-label="Copy folder path"
                  onClick={() => {
                    // copyText shows its own failure.
                    copyText(folder).catch(() => {})
                  }}
                >
                  <CopyIcon className="size-3.5" />
                </Button>
              </WithTooltip>
            </>
          ) : (
            "Not installed"
          )}
        </dd>
        {extensions.length > 0 ? (
          <>
            <dt className="text-muted-foreground">Extensions</dt>
            <dd>
              <ul className="space-y-0.5">
                {extensions.map((ext) => (
                  <li key={ext.id}>
                    {ext.label}
                    <span className="text-muted-foreground">
                      {" · "}
                      {extensionState(ext)}
                    </span>
                  </li>
                ))}
              </ul>
            </dd>
          </>
        ) : null}
      </dl>
      {runtimeMessage ? (
        <p className="mt-2 text-xs text-muted-foreground">{runtimeMessage}</p>
      ) : null}
      {activeJobCount > 0 ? (
        <p className="mt-2 text-xs text-warning-foreground">
          {jobsAre(activeJobCount)} in the queue. Reinstall waits for the
          running job, then holds the rest until it finishes. Stop pauses the
          running job, and the rest wait until you resume or cancel it.
        </p>
      ) : null}
      <div className="mt-3 flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={runtimeBusy}
          onClick={() => setConfirmReinstall(true)}
        >
          Reinstall…
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={
            runtimeBusy ||
            !comfy?.installPath ||
            !installed ||
            comfy.status !== "stopped"
          }
          onClick={onStartComfy}
        >
          Start
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={
            runtimeBusy ||
            (comfy?.status !== "running" && comfy?.status !== "starting")
          }
          onClick={onStopComfy}
        >
          Stop
        </Button>
      </div>

      <AlertDialog open={confirmReinstall} onOpenChange={setConfirmReinstall}>
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Reinstall ComfyUI?</AlertDialogTitle>
            <AlertDialogDescription>
              This replaces ComfyUI with a fresh copy, which can mean a download
              of about 2 GB. Your models, gallery and settings are kept.
              {activeJobCount > 0
                ? ` ${jobsAre(activeJobCount)} in the queue: the running job finishes first, and the rest wait until the reinstall is done.`
                : ""}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button />}
              disabled={runtimeBusy}
              onClick={onInstallComfy}
            >
              Reinstall
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </div>
  )
}
