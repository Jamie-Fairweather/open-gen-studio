"use client"

import { useEffect } from "react"
import { useStudioStore } from "@/components/studio/store"
import { PromptToolsPanel } from "@/components/tools/prompt-tools-panel"
import { ToolChipRow, ToolFieldLabel } from "@/components/tools/tool-shell"
import { Textarea } from "@/components/ui/textarea"
import { ENHANCE_MODES, STYLE_LOOKS } from "@/lib/prompt-tools"

/**
 * Prompt Enhancer: enhance and edit an idea. Does not write the studio until confirmed.
 *
 * Every visit takes a handoff carrying a prompt as a fresh session (as the studio's Enhance
 * button does), and an empty idea box picks up the studio prompt.
 */
export function PromptEnhancerPanel() {
  const consumeToolsHandoff = useStudioStore((s) => s.consumeToolsHandoff)
  const seedPromptEnhance = useStudioStore((s) => s.seedPromptEnhance)
  const state = useStudioStore((s) => s.promptEnhance)
  const patch = useStudioStore((s) => s.patchPromptEnhance)

  const { input, result, mode, styleLook, busy } = state

  useEffect(() => {
    const handoff = consumeToolsHandoff()
    // seedPromptEnhance leaves a running enhance alone and says so.
    if (handoff?.prompt?.trim()) {
      seedPromptEnhance(handoff.prompt)
      return
    }
    const { prompt, promptEnhance } = useStudioStore.getState()
    if (!promptEnhance.busy && !promptEnhance.input.trim() && prompt.trim()) {
      patch({ input: prompt.trim() })
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per visit
  }, [])

  return (
    <PromptToolsPanel
      tool="promptEnhance"
      title="Prompt Enhancer"
      description="Expand a short idea into a model-ready prompt."
      providerId="enhancer"
      runLabel="Enhance"
      canRun={Boolean(input.trim())}
      resultTitle="Enhanced prompt"
      emptyText="Enhanced text appears here. Nothing is written to Image Studio until you confirm."
      controls={
        <>
          <label className="flex flex-col gap-2">
            <ToolFieldLabel>Your idea</ToolFieldLabel>
            <Textarea
              value={input}
              onChange={(e) => patch({ input: e.target.value })}
              disabled={busy}
              rows={6}
              placeholder="A short subject or rough prompt…"
              className="min-h-32 resize-y"
            />
          </label>
          <ToolChipRow
            label="Mode"
            options={ENHANCE_MODES.map((m) => ({ id: m.id, label: m.label }))}
            value={mode}
            onChange={(v) => patch({ mode: v })}
            disabled={busy}
          />
          {mode === "style" ? (
            <ToolChipRow
              label="Look"
              options={STYLE_LOOKS}
              value={styleLook}
              onChange={(v) => patch({ styleLook: v })}
              disabled={busy}
            />
          ) : null}
        </>
      }
    >
      <Textarea
        value={result}
        onChange={(e) => patch({ result: e.target.value })}
        placeholder={busy ? "Working…" : "Enhanced prompt"}
        rows={10}
        className="min-h-48 resize-y"
      />
    </PromptToolsPanel>
  )
}
