import type { Dispatch, SetStateAction } from "react"
import { notify, notifyInfo } from "@/lib/notify"

/** Toast id for "Prompt replaced · Undo"; a second send replaces the first toast. */
export const USE_IN_STUDIO_TOAST_ID = "tools-use-in-studio"

/**
 * Write a tool result into Image Studio and navigate there. When that replaces a prompt
 * or negative the user had, a toast offers Undo, which puts both back.
 */
export function applyPromptToStudio(opts: {
  prompt: string
  negative: string | null | undefined
  hasNegativePrompt: boolean
  /** What Image Studio holds now, read just before the write (for Undo). */
  previous: { prompt: string; controlValues: Record<string, unknown> }
  setPrompt: (prompt: string) => void
  setControlValues: Dispatch<SetStateAction<Record<string, unknown>>>
  router: { push: (href: string) => void }
}) {
  const prompt = opts.prompt.trim()
  if (!prompt) {
    notifyInfo("Prompt required", "Enter a prompt first.", "generate")
    return
  }
  const before = opts.previous
  const negative = opts.hasNegativePrompt ? opts.negative || null : null
  opts.setPrompt(prompt)
  if (negative) {
    opts.setControlValues((prev) => ({ ...prev, negative }))
  }
  opts.router.push("/image")

  const hadNegative = "negative" in before.controlValues
  const oldNegative = before.controlValues.negative
  const replacedPrompt = before.prompt.trim() !== "" && before.prompt !== prompt
  const replacedNegative =
    negative !== null &&
    typeof oldNegative === "string" &&
    oldNegative.trim() !== "" &&
    oldNegative !== negative
  if (!replacedPrompt && !replacedNegative) return
  notify({
    id: USE_IN_STUDIO_TOAST_ID,
    title: "Prompt replaced",
    description: "The tool's prompt is now in Image Studio.",
    type: "success",
    action: {
      label: "Undo",
      onClick: () => {
        opts.setPrompt(before.prompt)
        if (!negative) return
        opts.setControlValues((prev) => {
          const next = { ...prev }
          if (hadNegative) next.negative = oldNegative
          else delete next.negative
          return next
        })
      },
    },
  })
}
