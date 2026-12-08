"use client"

import { useId } from "react"
import { Label } from "@/components/ui/label"
import { Radio, RadioGroup } from "@/components/ui/radio-group"
import { parseStartIn, type StartIn } from "@/lib/app-mode"

const OPTIONS: { id: StartIn; label: string }[] = [
  { id: "last", label: "Where I left off" },
  { id: "studio", label: "Studio" },
  { id: "chat", label: "Chat" },
]

/** Settings card props: where the app opens. */
export type SettingsStartModeCardProps = {
  startIn: StartIn
  saving: boolean
  onChange: (startIn: StartIn) => void
}

/**
 * "Start in: Where I left off / Studio / Chat": where the app opens at launch. Where I
 * left off (the default) reopens the mode it was closed in, on the page it was on; Studio
 * or Chat opens in that mode every time. Only shown while Chat mode is on.
 */
export function SettingsStartModeCard({
  startIn,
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
        Where Open Gen Studio opens. You can switch any time with the Chat |
        Studio toggle at the top of the window.
      </p>
      <RadioGroup
        aria-labelledby={labelId}
        value={startIn}
        onValueChange={(next) => onChange(parseStartIn(String(next)))}
        disabled={saving}
        className="mt-3 flex-row flex-wrap gap-x-5 gap-y-2"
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
