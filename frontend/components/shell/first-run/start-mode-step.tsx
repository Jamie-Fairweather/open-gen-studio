"use client"

import { useId } from "react"
import { Button } from "@/components/ui/button"
import {
  RadioGroupPrimitive,
  RadioPrimitive,
} from "@/components/ui/radio-group"
import type { AppMode } from "@/lib/app-mode"
import { cn } from "@/lib/utils"
import {
  ChatModeIllustration,
  StudioModeIllustration,
} from "./mode-illustrations"
import { SelectionMark } from "./option-card"
import { FirstRunStepFrame, useStageBusy } from "./step-frame"

/** The two cards, Studio first: it is the one picked until the user picks (this is Open Gen *Studio*). */
const MODES: {
  id: AppMode
  name: string
  description: string
  Illustration: typeof ChatModeIllustration
}[] = [
  {
    id: "studio",
    name: "Studio",
    description:
      "Full control: pick a Blueprint, tune settings, edit and upscale by hand.",
    Illustration: StudioModeIllustration,
  },
  {
    id: "chat",
    name: "Chat",
    description: "Describe what you want, then keep asking for changes.",
    Illustration: ChatModeIllustration,
  },
]

/**
 * Start-mode step (Chat mode on): "How do you want to start?" with a Studio card and a
 * Chat card side by side, each with a drawing of the mode, its name and one line on
 * what it is for. They work as a radio group (arrow keys move the pick); Studio starts
 * picked. Chat makes the next steps ask for a chat model; Studio skips that. The app
 * opens in the picked mode, and Settings can change it later.
 */
export function StartModeStep({
  selected,
  onSelect,
  onContinue,
  onBack,
}: {
  /** The user's pick so far; null shows Studio as picked. */
  selected: AppMode | null
  onSelect: (mode: AppMode) => void
  /** Go on with the mode shown as picked. */
  onContinue: (mode: AppMode) => void
  /** Shows Back when set (only on a PC that saw the Hardware step). */
  onBack?: () => void
}) {
  const stageBusy = useStageBusy()
  const labelId = useId()
  const choice = selected ?? "studio"

  return (
    <FirstRunStepFrame
      step="mode"
      title="How do you want to start?"
      onBack={onBack}
      primary={
        <Button
          type="button"
          disabled={stageBusy}
          onClick={() => onContinue(choice)}
        >
          Continue
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        <p id={labelId} className="text-center text-sm text-muted-foreground">
          Pick the way you like to work. You can switch any time from the top of
          the window.
        </p>
        <RadioGroupPrimitive
          aria-labelledby={labelId}
          value={choice}
          onValueChange={(next) => onSelect(next as AppMode)}
          className="grid grid-cols-1 gap-3 sm:grid-cols-2"
        >
          {MODES.map(({ id, name, description, Illustration }) => (
            <ModeCard
              key={id}
              id={id}
              name={name}
              description={description}
              picked={choice === id}
            >
              <Illustration />
            </ModeCard>
          ))}
        </RadioGroupPrimitive>
      </div>
    </FirstRunStepFrame>
  )
}

function ModeCard({
  id,
  name,
  description,
  picked,
  children,
}: {
  id: AppMode
  name: string
  description: string
  picked: boolean
  children: React.ReactNode
}) {
  const nameId = useId()
  const descriptionId = useId()
  return (
    <RadioPrimitive.Root
      value={id}
      nativeButton
      render={<button type="button" />}
      aria-labelledby={nameId}
      aria-describedby={descriptionId}
      className={cn(
        "flex flex-col gap-3 rounded-xl border p-3 text-left transition-colors",
        "focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
        picked
          ? "border-primary bg-primary/5"
          : "border-border hover:bg-muted/50"
      )}
    >
      {children}
      <span className="flex items-start gap-2.5">
        <SelectionMark selected={picked} className="mt-0.5" />
        <span className="flex min-w-0 flex-col gap-0.5">
          <span id={nameId} className="text-sm font-medium text-foreground">
            {name}
          </span>
          <span id={descriptionId} className="text-xs text-muted-foreground">
            {description}
          </span>
        </span>
      </span>
    </RadioPrimitive.Root>
  )
}
