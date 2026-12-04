"use client"

import { useId, type ReactNode } from "react"
import { Switch } from "@/components/ui/switch"

/** Settings card props: one on/off setting, named by `title`. */
export type SettingsSwitchCardProps = {
  title: string
  description: ReactNode
  enabled: boolean
  saving: boolean
  onChange: (enabled: boolean) => void
}

/** A Settings card with one switch, which takes its accessible name from `title`. */
export function SettingsSwitchCard({
  title,
  description,
  enabled,
  saving,
  onChange,
}: SettingsSwitchCardProps) {
  const labelId = useId()
  return (
    <div className="rounded-xl border p-4">
      <div className="flex items-start justify-between gap-3">
        <div>
          <p id={labelId} className="font-medium">
            {title}
          </p>
          <p className="mt-1 text-xs text-muted-foreground">{description}</p>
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
