"use client"

import { useEffect, useEffectEvent, useState } from "react"
import type { OnboardingStep } from "@/lib/first-run"
import type { StageAnim } from "./step-frame"

const EXIT_MS = 350
/** Opacity-only handoff — no blur/slide (those stutter on heavy steps). */
const STAGE_FADE_MS = 100

/** The cover's own fade: `enter` → `run` while showing, `exit` → `hidden` on close. */
export type CoverPhase = "hidden" | "enter" | "run" | "exit"

/**
 * The cover's show/hide lifecycle. It is `active` while `wanted`, and once showing it
 * also stays up while `holdOpen`. It fades in once active and `canShow`, and fades out
 * once no longer active; `onHidden` runs when the fade-out ends.
 */
export function useCoverPhase({
  wanted,
  holdOpen,
  canShow,
  onHidden,
}: {
  wanted: boolean
  /** Keeps a cover that is already showing up (it never opens one). */
  holdOpen: boolean
  /** Everything the first frame needs is loaded. */
  canShow: boolean
  onHidden: () => void
}): { phase: CoverPhase; readyToShow: boolean } {
  const [phase, setPhase] = useState<CoverPhase>("hidden")
  const hidden = useEffectEvent(onHidden)
  const active = wanted || (phase !== "hidden" && holdOpen)
  const readyToShow = active && canShow

  // Show: hidden → enter, then a separate effect advances to run.
  // Defer setState out of the effect body (react-hooks/set-state-in-effect).
  useEffect(() => {
    if (!(readyToShow && phase === "hidden")) return
    const id = requestAnimationFrame(() => setPhase("enter"))
    return () => cancelAnimationFrame(id)
  }, [readyToShow, phase])

  useEffect(() => {
    if (phase !== "enter") return
    const id = requestAnimationFrame(() => setPhase("run"))
    return () => cancelAnimationFrame(id)
  }, [phase])

  useEffect(() => {
    if (!(!active && (phase === "enter" || phase === "run"))) return
    let hideAt = 0
    const id = requestAnimationFrame(() => {
      setPhase("exit")
      hideAt = window.setTimeout(() => {
        setPhase("hidden")
        hidden()
      }, EXIT_MS)
    })
    return () => {
      cancelAnimationFrame(id)
      window.clearTimeout(hideAt)
    }
  }, [active, phase])

  return { phase, readyToShow }
}

/**
 * Opacity handoff between steps: the visible `stageStep` lags `step` by one fade, so the
 * old step fades out before the new one fades in. Reduced motion swaps at once.
 * `jumpTo` shows a step with no fade (a resume).
 */
export function useStageHandoff({
  step,
  reducedMotion,
}: {
  step: OnboardingStep
  reducedMotion: boolean
}): {
  stageStep: OnboardingStep
  anim: StageAnim
  jumpTo: (step: OnboardingStep) => void
} {
  const [stageStep, setStageStep] = useState<OnboardingStep>(step)
  const [anim, setAnim] = useState<StageAnim>("shown")

  useEffect(() => {
    if (step === stageStep) return
    if (reducedMotion) {
      const id = requestAnimationFrame(() => {
        setStageStep(step)
        setAnim("shown")
      })
      return () => cancelAnimationFrame(id)
    }
    let cancelled = false
    const startExit = requestAnimationFrame(() => setAnim("exit"))
    const exitAt = window.setTimeout(() => {
      if (cancelled) return
      setStageStep(step)
      setAnim("enter")
    }, STAGE_FADE_MS)
    return () => {
      cancelled = true
      cancelAnimationFrame(startExit)
      window.clearTimeout(exitAt)
    }
  }, [step, stageStep, reducedMotion])

  // One paint at opacity 0, then fade in — timer beats nested rAF in tests/Tauri.
  useEffect(() => {
    if (anim !== "enter") return
    const enterAt = window.setTimeout(
      () => setAnim("shown"),
      reducedMotion ? 0 : 16
    )
    return () => window.clearTimeout(enterAt)
  }, [anim, reducedMotion])

  function jumpTo(next: OnboardingStep) {
    setStageStep(next)
    setAnim("shown")
  }

  return { stageStep, anim, jumpTo }
}
