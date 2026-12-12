"use client"

import { FolderSearchIcon } from "lucide-react"
import { useState } from "react"
import { Button } from "@/components/ui/button"

/**
 * Settings > Gallery: "Rescan gallery folder" lists again the images that are in the
 * gallery folder but not in the gallery, such as one put back from the Recycle Bin after
 * it was deleted. `onRescan` reports the result itself (a toast).
 */
export function SettingsGalleryCard({
  onRescan,
}: {
  onRescan: () => Promise<void>
}) {
  const [scanning, setScanning] = useState(false)

  async function rescan() {
    setScanning(true)
    try {
      await onRescan()
    } finally {
      setScanning(false)
    }
  }

  return (
    <div className="rounded-xl border p-4">
      <div className="flex items-start justify-between gap-3">
        <div>
          <p className="font-medium">Gallery folder</p>
          <p className="mt-1 text-xs text-muted-foreground">
            Put an image back from the Recycle Bin? Rescan the gallery folder to
            show it in the gallery again, with its prompt and settings when the
            file still has them.
          </p>
        </div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={scanning}
          onClick={() => {
            // The rescan shows its own failure.
            rescan().catch(() => {})
          }}
        >
          <FolderSearchIcon />
          {scanning ? "Scanning…" : "Rescan gallery folder"}
        </Button>
      </div>
    </div>
  )
}
