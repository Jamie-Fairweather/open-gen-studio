"use client"

import { Tabs, TabsList, TabsTab } from "@/components/ui/tabs"
import type { AppMode } from "@/lib/app-mode"

const MODES: { id: AppMode; label: string }[] = [
  { id: "chat", label: "Chat" },
  { id: "studio", label: "Studio" },
]

/**
 * The titlebar's Chat | Studio switch: a two-part segmented control (coss Tabs) that
 * shows the current mode and asks for the other one. It doesn't change the mode itself:
 * `onSwitch` changes page, and the mode follows the page, so a cancelled switch (unsaved
 * edits kept) leaves it as it was. Clicking the selected segment calls `onSwitch` with
 * the current mode, so a page both modes share (Settings, Downloads) can go back to that
 * mode's page. Arrow keys move between the two; Enter or Space switches.
 */
export function ModeToggle({
  mode,
  onSwitch,
}: {
  mode: AppMode
  onSwitch: (mode: AppMode) => void
}) {
  return (
    <Tabs
      value={mode}
      onValueChange={(next) => {
        if (next !== mode) onSwitch(next as AppMode)
      }}
    >
      <TabsList aria-label="Mode" className="p-0.5">
        {MODES.map((m) => (
          <TabsTab
            key={m.id}
            value={m.id}
            // Tabs report only a change of value, so the selected segment needs its own click.
            onClick={m.id === mode ? () => onSwitch(m.id) : undefined}
            className="h-6 px-2.5 text-xs sm:h-6 sm:text-xs"
          >
            {m.label}
          </TabsTab>
        ))}
      </TabsList>
    </Tabs>
  )
}
