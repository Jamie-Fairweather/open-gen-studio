"use client"

import { RefreshCwIcon, Trash2Icon } from "lucide-react"
import { useEffect, useState } from "react"
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import { notifyUninstallSummary } from "@/lib/catalog-install"
import { formatBytes } from "@/lib/format"
import {
  cleanStorage,
  getStorageReport,
  isTauri,
  removeAllAppData,
  uninstallCatalogRow,
  type CleanupKind,
  type DownloadSpec,
  type StorageCleanup,
  type StorageExtra,
  type StorageReport,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notifySuccess, notifyWarning } from "@/lib/notify"
import {
  categoryShare,
  CLEANUP_COPY,
  cleanupResultMessage,
  extraKey,
  itemCount,
  STORAGE_CATEGORY_LABELS,
} from "@/lib/storage-view"

/** Most file names a clean-up lists before "and N more". */
const MAX_ITEMS_SHOWN = 20

/**
 * Settings > Storage: space by category, clean-ups for what the app no longer needs,
 * Uninstall for upscalers and Prompt Tools, and "Remove all app data" (which quits the
 * app). `onUploadsCleaned` lets the Image to Prompt panel drop an upload that was just
 * deleted; `onExtraUninstalled` lets screens that cached an extra's state check it again.
 */
export function SettingsStorageCard({
  onUploadsCleaned,
  onExtraUninstalled,
}: {
  onUploadsCleaned?: () => void
  onExtraUninstalled?: (spec: DownloadSpec) => void
}) {
  const [report, setReport] = useState<StorageReport | null>(null)
  // Bumped to measure again; measuring until `measured` catches up.
  const [reload, setReload] = useState(0)
  const [measured, setMeasured] = useState(-1)
  const loading = measured !== reload
  const [cleaning, setCleaning] = useState<CleanupKind | null>(null)
  const [confirming, setConfirming] = useState<StorageCleanup | null>(null)
  // The extra being uninstalled (by `extraKey`), and the one waiting for a confirm.
  const [uninstalling, setUninstalling] = useState<string | null>(null)
  const [confirmingExtra, setConfirmingExtra] = useState<StorageExtra | null>(
    null
  )
  const busy = cleaning !== null || uninstalling !== null
  const [removeOpen, setRemoveOpen] = useState(false)
  const [removing, setRemoving] = useState(false)

  useEffect(() => {
    if (!isTauri()) return
    let cancelled = false
    void getStorageReport()
      .then((next) => {
        if (!cancelled) setReport(next)
      })
      .catch((e) => {
        if (!cancelled) notifyHostError(e, "Couldn't measure storage")
      })
      .finally(() => {
        if (!cancelled) setMeasured(reload)
      })
    return () => {
      cancelled = true
    }
  }, [reload])

  async function clean(kind: CleanupKind) {
    setCleaning(kind)
    try {
      const result = await cleanStorage(kind)
      const message = cleanupResultMessage(result)
      if (message.ok) notifySuccess(message.title, message.description)
      else notifyWarning(message.title, message.description)
      if (kind === "uploads") onUploadsCleaned?.()
    } catch (e) {
      notifyHostError(e, "Couldn't free space")
    } finally {
      setCleaning(null)
      setReload((n) => n + 1)
    }
  }

  async function uninstallExtra(extra: StorageExtra) {
    setUninstalling(extraKey(extra.spec))
    try {
      const summary = await uninstallCatalogRow(extra.spec)
      notifyUninstallSummary(extra.name, summary)
      onExtraUninstalled?.(extra.spec)
    } catch (e) {
      notifyHostError(e, `Couldn't uninstall ${extra.name}`)
    } finally {
      setUninstalling(null)
      setReload((n) => n + 1)
    }
  }

  async function removeEverything() {
    setRemoving(true)
    try {
      // On success the app quits and a clean-up removes the data once it has.
      await removeAllAppData()
    } catch (e) {
      setRemoving(false)
      setRemoveOpen(false)
      notifyHostError(e, "Couldn't remove app data")
    }
  }

  if (!isTauri()) return null

  const total = report?.totalBytes ?? 0

  return (
    <div className="rounded-xl border p-4">
      <div className="flex items-start justify-between gap-2">
        <div>
          <p className="font-medium">Storage</p>
          <p className="mt-1 text-xs text-muted-foreground">
            {report
              ? `${formatBytes(total)} used by your library.`
              : "How much space the app uses, and what you can free."}
          </p>
        </div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={loading || busy}
          onClick={() => setReload((n) => n + 1)}
        >
          <RefreshCwIcon className={loading ? "animate-spin" : undefined} />
          {loading ? "Measuring…" : "Refresh"}
        </Button>
      </div>

      {report ? (
        <>
          <ul className="mt-3 flex flex-col gap-2" aria-label="Space used">
            {report.categories
              .filter((c) => c.bytes > 0)
              .map((c) => (
                <li key={c.kind} className="flex flex-col gap-1">
                  <div className="flex justify-between gap-2 text-xs">
                    <span>{STORAGE_CATEGORY_LABELS[c.kind]}</span>
                    <span className="text-muted-foreground tabular-nums">
                      {formatBytes(c.bytes)}
                    </span>
                  </div>
                  <div className="h-1.5 overflow-hidden rounded-full bg-muted">
                    <div
                      className="h-full rounded-full bg-muted-foreground/70"
                      style={{ width: `${categoryShare(c.bytes, total)}%` }}
                    />
                  </div>
                </li>
              ))}
          </ul>

          <div className="mt-4">
            <p className="text-xs font-medium">Free up space</p>
            {report.cleanups.length === 0 ? (
              <p className="mt-1 text-xs text-muted-foreground">
                Nothing to clean up right now.
              </p>
            ) : (
              <ul className="mt-2 flex flex-col gap-2">
                {report.cleanups.map((c) => (
                  <CleanupRow
                    key={c.kind}
                    cleanup={c}
                    busy={cleaning === c.kind}
                    disabled={busy || removing}
                    onClean={() => setConfirming(c)}
                  />
                ))}
              </ul>
            )}
          </div>

          {report.extras.length > 0 ? (
            <div className="mt-4">
              <p className="text-xs font-medium">Optional add-ons</p>
              <p className="mt-1 text-xs text-muted-foreground">
                Kept until you uninstall them. Files another Blueprint or tool
                still needs stay, and you can install any of them again later.
              </p>
              <ul
                className="mt-2 flex flex-col gap-2"
                aria-label="Optional add-ons"
              >
                {report.extras.map((extra) => (
                  <ExtraRow
                    key={extraKey(extra.spec)}
                    extra={extra}
                    busy={uninstalling === extraKey(extra.spec)}
                    disabled={busy || removing}
                    onUninstall={() => setConfirmingExtra(extra)}
                  />
                ))}
              </ul>
            </div>
          ) : null}
        </>
      ) : null}

      <div className="mt-4 border-t pt-3">
        <p className="text-xs font-medium">Remove all app data</p>
        <p className="mt-1 text-xs text-muted-foreground">
          Deletes your models, ComfyUI, gallery, settings and saved tokens from
          this PC, then quits. Use it before uninstalling to get all the space
          back.
        </p>
        <Button
          type="button"
          size="sm"
          variant="destructive-outline"
          className="mt-2"
          disabled={removing || busy}
          onClick={() => setRemoveOpen(true)}
        >
          <Trash2Icon />
          Remove all app data…
        </Button>
      </div>

      <AlertDialog
        open={confirming !== null}
        onOpenChange={(open) => {
          if (!open) setConfirming(null)
        }}
      >
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {confirming ? `${CLEANUP_COPY[confirming.kind].title}?` : ""}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {confirming
                ? `This deletes ${itemCount(confirming.items.length)} (${formatBytes(confirming.bytes)}). It can't be undone.`
                : ""}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                // clean shows its own failure.
                if (confirming) clean(confirming.kind).catch(() => {})
              }}
            >
              {confirming ? CLEANUP_COPY[confirming.kind].action : "Delete"}
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>

      <AlertDialog
        open={confirmingExtra !== null}
        onOpenChange={(open) => {
          if (!open) setConfirmingExtra(null)
        }}
      >
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {confirmingExtra ? `Uninstall ${confirmingExtra.name}?` : ""}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {confirmingExtra
                ? `This deletes its files (${formatBytes(confirmingExtra.bytes)}) that nothing else needs. You can install it again later.`
                : ""}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                // uninstallExtra shows its own failure.
                if (confirmingExtra)
                  uninstallExtra(confirmingExtra).catch(() => {})
              }}
            >
              Uninstall
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>

      <AlertDialog
        open={removeOpen}
        onOpenChange={(open) => {
          if (!removing) setRemoveOpen(open)
        }}
      >
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Remove all app data?</AlertDialogTitle>
            <AlertDialogDescription>
              Open Gen Studio stops everything, quits, and then deletes all its
              data from this PC: models, ComfyUI, your gallery, Blueprints and
              LoRAs you made, settings and saved tokens. It can&apos;t be
              undone. In a folder you picked yourself, only the app&apos;s own
              files are deleted.
            </AlertDialogDescription>
          </AlertDialogHeader>
          {report && report.dataLocations.length > 0 ? (
            <ul className="mx-6 mb-2 flex flex-col gap-1 font-mono text-2xs break-all text-muted-foreground select-text">
              {report.dataLocations.map((path) => (
                <li key={path}>{path}</li>
              ))}
            </ul>
          ) : null}
          <AlertDialogFooter>
            <AlertDialogClose
              render={<Button variant="outline" />}
              disabled={removing}
            >
              Cancel
            </AlertDialogClose>
            <Button
              type="button"
              variant="destructive"
              disabled={removing}
              onClick={() => {
                // removeEverything shows its own failure.
                removeEverything().catch(() => {})
              }}
            >
              {removing ? "Stopping…" : "Remove everything and quit"}
            </Button>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </div>
  )
}

/** One upscaler, custom node or Prompt Tools model: its name, size and Uninstall button. */
function ExtraRow({
  extra,
  busy,
  disabled,
  onUninstall,
}: {
  extra: StorageExtra
  busy: boolean
  disabled: boolean
  onUninstall: () => void
}) {
  return (
    <li className="flex items-center justify-between gap-3 rounded-lg border p-3">
      <p className="min-w-0 truncate text-xs font-medium">
        {extra.name}{" "}
        <span className="font-normal text-muted-foreground tabular-nums">
          · {formatBytes(extra.bytes)}
        </span>
      </p>
      <Button
        type="button"
        size="sm"
        variant="outline"
        disabled={disabled}
        onClick={onUninstall}
        aria-label={`Uninstall ${extra.name}`}
      >
        {busy ? "Working…" : "Uninstall"}
      </Button>
    </li>
  )
}

/** One clean-up: what it is, how much it frees, the files it deletes, and its button. */
function CleanupRow({
  cleanup,
  busy,
  disabled,
  onClean,
}: {
  cleanup: StorageCleanup
  busy: boolean
  disabled: boolean
  onClean: () => void
}) {
  const copy = CLEANUP_COPY[cleanup.kind]
  const shown = cleanup.items.slice(0, MAX_ITEMS_SHOWN)
  const more = cleanup.items.length - shown.length
  return (
    <li className="rounded-lg border p-3">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <p className="text-xs font-medium">
            {copy.title}{" "}
            <span className="font-normal text-muted-foreground tabular-nums">
              · {formatBytes(cleanup.bytes)}
            </span>
          </p>
          <p className="mt-0.5 text-xs text-muted-foreground">
            {copy.description}
          </p>
        </div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={disabled}
          onClick={onClean}
          aria-label={`${copy.action}: ${copy.title}`}
        >
          {busy ? "Working…" : copy.action}
        </Button>
      </div>
      {shown.length > 0 ? (
        <details className="mt-2 text-xs">
          <summary className="cursor-pointer text-muted-foreground">
            Show {itemCount(cleanup.items.length)}
          </summary>
          <ul className="mt-1 flex flex-col gap-0.5 font-mono text-2xs break-all text-muted-foreground select-text">
            {shown.map((item) => (
              <li key={item}>{item}</li>
            ))}
            {more > 0 ? <li>and {more} more</li> : null}
          </ul>
        </details>
      ) : null}
    </li>
  )
}
