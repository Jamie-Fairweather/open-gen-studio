"use client"

import { useId } from "react"
import { Switch } from "@/components/ui/switch"

/** Settings card props: the "work finished" OS notification toggle. */
export type SettingsNotificationsCardProps = {
  enabled: boolean
  saving: boolean
  onChange: (enabled: boolean) => void
}

/**
 * Turns the OS notification on or off. The app posts it (from Rust) when a run of generations
 * or installs ends while its window isn't focused.
 */
export function SettingsNotificationsCard({
  enabled,
  saving,
  onChange,
}: SettingsNotificationsCardProps) {
  const labelId = useId()
  return (
    <div className="rounded-xl border p-4">
      <div className="flex items-start justify-between gap-3">
        <div>
          <p id={labelId} className="font-medium">
            Notify me when work finishes
          </p>
          <p className="mt-1 text-xs text-muted-foreground">
            Shows a system notification when images or installs finish while
            Open Gen Studio is in the background.
          </p>
        </div>
        <Switch
          checked={enabled}
          disabled={saving}
          onCheckedChange={onChange}
          aria-labelledby={labelId}
        />
      </div>
    </div>
  )
}
