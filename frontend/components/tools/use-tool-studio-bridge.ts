"use client"

import { useRouter } from "next/navigation"
import { selectHasNegativePrompt } from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { applyPromptToStudio } from "@/components/tools/apply-prompt-to-studio"

/**
 * Shared Image Studio handoff for the Prompt Tools panels. On /tools the store keeps the active
 * Image Blueprint loaded, so its negative control is known here (and receives the tool's
 * negative).
 */
export function useToolStudioBridge() {
  const router = useRouter()
  const setPrompt = useStudioStore((s) => s.setPrompt)
  const setControlValues = useStudioStore((s) => s.setControlValues)
  const hasNegativePrompt = useStudioSelector(selectHasNegativePrompt)

  function sendToStudio(prompt: string, negative: string | null | undefined) {
    const { prompt: current, controlValues } = useStudioStore.getState()
    applyPromptToStudio({
      prompt,
      negative,
      hasNegativePrompt,
      previous: { prompt: current, controlValues },
      setPrompt,
      setControlValues,
      router,
    })
  }

  return { sendToStudio, hasNegativePrompt }
}
