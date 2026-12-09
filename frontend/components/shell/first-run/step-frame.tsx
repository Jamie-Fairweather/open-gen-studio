"use client"

import { createContext, useContext, useLayoutEffect, useRef } from "react"
import type { FirstRunStep } from "@/lib/first-run"
import { SectionLabel } from "@/components/shell/section-label"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

const STEP_LABEL: Record<FirstRunStep, string> = {
  specs: "Hardware",
  mode: "Start",
  storage: "Storage",
  gpu: "GPU",
  blueprint: "Blueprint",
  "chat-model": "Chat model",
  install: "Install",
}

/** Step fade state: `exit` / `enter` while one step hands off to the next. */
export type StageAnim = "shown" | "exit" | "enter"

/** The step handoff the overlay is running; steps disable their buttons mid-fade. */
export type FirstRunStage = {
  anim: StageAnim
  reducedMotion: boolean
}

const FirstRunStageContext = createContext<FirstRunStage>({
  anim: "shown",
  reducedMotion: false,
})

/** Provides the overlay's step handoff to the step components. */
export const FirstRunStageProvider = FirstRunStageContext.Provider

/** True while steps are fading, so a click can't act on a step that is leaving. */
export function useStageBusy(): boolean {
  const { anim } = useContext(FirstRunStageContext)
  return anim === "exit" || anim === "enter"
}

/**
 * One wizard step's layout: the fading stage (title + body) above a footer that stays
 * put (Back, the step name, the main action). Every step renders through this.
 */
export function FirstRunStepFrame({
  step,
  title,
  wide = false,
  onBack,
  backLabel = "Back",
  backDisabled = false,
  primary,
  children,
}: {
  step: FirstRunStep
  title: string
  /** Full-width stage that fills the height (the Blueprint grid); others stay centered. */
  wide?: boolean
  /** Shows Back when set. */
  onBack?: () => void
  /** The Back button's text, when going back means something more specific. */
  backLabel?: string
  backDisabled?: boolean
  primary: React.ReactNode
  children: React.ReactNode
}) {
  const { anim, reducedMotion } = useContext(FirstRunStageContext)
  const busy = anim === "exit" || anim === "enter"
  const headingRef = useRef<HTMLHeadingElement>(null)

  // The control that was focused left with the old step: put focus on this step's
  // heading so the keyboard and screen readers start from the new step. A layout
  // effect, so focus moves in the same commit that shows the heading: the step swap
  // runs from a timer, and a plain effect can land a task later, leaving focus on
  // <body> in between (where a keypress or a check would find it).
  useLayoutEffect(() => {
    const heading = headingRef.current
    const cover = heading?.closest<HTMLElement>("[role='dialog']")
    const active = document.activeElement
    if (!heading || !cover) return
    // Something inside the cover (e.g. a titlebar button) still has focus: leave it.
    if (active && active !== cover && cover.contains(active)) return
    heading.focus({ preventScroll: true })
  }, [])

  return (
    <>
      <div
        className={cn(
          "relative flex min-h-0 flex-1 flex-col py-6",
          wide ? "overflow-hidden" : "justify-center overflow-y-auto"
        )}
      >
        <div
          className={cn(
            "mx-auto flex w-full flex-col",
            wide ? "h-full min-h-0 max-w-4xl" : "max-w-lg",
            !reducedMotion && "transition-opacity duration-100 ease-out",
            busy ? "opacity-0" : "opacity-100"
          )}
        >
          <h1
            ref={headingRef}
            tabIndex={-1}
            className="mb-3 shrink-0 text-center font-heading text-xl font-semibold tracking-tight text-foreground outline-none sm:text-2xl"
          >
            {title}
          </h1>
          {children}
        </div>
      </div>

      <footer className="shrink-0 border-t border-border/50 py-4">
        <div className="grid min-h-9 grid-cols-[1fr_auto_1fr] items-center gap-3">
          <div className="flex min-w-0 items-center justify-start">
            {onBack ? (
              <Button
                type="button"
                variant="ghost"
                disabled={backDisabled || busy}
                onClick={onBack}
              >
                {backLabel}
              </Button>
            ) : null}
          </div>
          <SectionLabel>Setup · {STEP_LABEL[step]}</SectionLabel>
          <div className="flex min-w-0 items-center justify-end">{primary}</div>
        </div>
      </footer>
    </>
  )
}
