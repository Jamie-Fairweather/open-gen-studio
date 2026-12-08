"use client"

import { useId } from "react"
import { Label } from "@/components/ui/label"
import { Radio, RadioGroup } from "@/components/ui/radio-group"
import type { AppMode } from "@/lib/app-mode"

const OPTIONS: { id: AppMode; label: string }[] = [
  { id: "chat", label: "Chat" },
  { id: "studio", label: "Studio" },
]

/** Settings card props: the mode the app opens in. */
export type SettingsStartModeCardProps = {
  startMode: AppMode
  saving: boolean
  onChange: (mode: AppMode) => void
}

/**
 * "Start in: Chat / Studio": the mode the app opens in at launch, first picked during
 * setup. Only shown while Chat mode is on.
 */
export function SettingsStartModeCard({
  startMode,
  saving,
  onChange,
}: SettingsStartModeCardProps) {
  const labelId = useId()
  return (
    <div className="rounded-xl border p-4">
      <p id={labelId} className="font-medium">
        Start in
      </p>
      <p className="mt-1 text-xs text-muted-foreground">
        The mode Open Gen Studio opens in. You can switch any time with the Chat
        | Studio toggle at the top of the window.
      </p>
      <RadioGroup
        aria-labelledby={labelId}
        value={startMode}
        onValueChange={(next) => onChange(next as AppMode)}
        disabled={saving}
        className="mt-3 flex-row gap-5"
      >
        {OPTIONS.map((option) => (
          <Label key={option.id} className="text-sm font-normal">
            <Radio value={option.id} />
            {option.label}
          </Label>
        ))}
      </RadioGroup>
    </div>
  )
}
