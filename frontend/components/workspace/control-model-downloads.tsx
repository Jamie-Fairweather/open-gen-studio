"use client"

import { DownloadIcon } from "lucide-react"
import { LicenseNote } from "@/components/catalog/license-info"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import type { ControlModelInfo } from "@/lib/host"

/** Props of a list of catalog models to download with one click. */
export type ControlModelDownloadsProps = {
  /** The rows to offer; installed ones are left out. */
  models: readonly ControlModelInfo[]
  /** Catalog ids downloading, queued or just clicked. */
  busyIds: readonly string[]
  onInstall: (id: string) => void
  disabled?: boolean
}

/**
 * The catalog's ControlNet or style reference models that are not installed
 * yet, each with its license and a Download button that queues it in Downloads
 * (pinned links, checked by SHA-256). Renders nothing when every row is
 * installed.
 */
export function ControlModelDownloads({
  models,
  busyIds,
  onInstall,
  disabled = false,
}: ControlModelDownloadsProps) {
  const missing = models.filter((m) => !m.ready)
  if (missing.length === 0) return null
  return (
    <ul className="flex flex-col gap-1.5" aria-label="Models to download">
      {missing.map((m) => {
        const busy = busyIds.includes(m.id)
        return (
          <li
            key={m.id}
            className="flex items-center justify-between gap-2 rounded-md border border-border/60 px-2 py-1.5"
          >
            <div className="flex min-w-0 flex-col gap-1">
              <div>
                <p className="truncate text-xs text-foreground">{m.name}</p>
                <p className="text-3xs text-muted-foreground">
                  {m.description}
                </p>
              </div>
              <LicenseNote license={m.license} />
            </div>
            <Button
              type="button"
              size="sm"
              variant="secondary"
              className="shrink-0"
              disabled={disabled || busy}
              aria-label={busy ? `Downloading ${m.name}` : `Download ${m.name}`}
              onClick={() => onInstall(m.id)}
            >
              {busy ? (
                <Spinner className="size-3.5" />
              ) : (
                <DownloadIcon className="size-3.5" />
              )}
              {busy ? "Getting" : "Download"}
            </Button>
          </li>
        )
      })}
    </ul>
  )
}
