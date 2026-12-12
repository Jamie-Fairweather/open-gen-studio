"use client"

import { useId, type ReactNode } from "react"
import { selectPromptToolsArch } from "@/components/studio/selectors"
import type { ToolKey } from "@/components/studio/slices/tools"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { ToolModelGate } from "@/components/tools/tool-model-gate"
import { ToolPanelChrome } from "@/components/tools/tool-panel-chrome"
import { ToolReasoning } from "@/components/tools/tool-reasoning"
import { ToolResultActions } from "@/components/tools/tool-result-actions"
import { ToolRunBar } from "@/components/tools/tool-run-bar"
import {
  ToolChipRow,
  ToolFieldLabel,
  ToolSurface,
  ToolSurfaceHeader,
} from "@/components/tools/tool-shell"
import { useToolStudioBridge } from "@/components/tools/use-tool-studio-bridge"
import { Switch } from "@/components/ui/switch"
import { archLabel } from "@/lib/creator-arches"
import { promptTargetOptions, type PromptTargetId } from "@/lib/prompt-tools"

/** The store actions of each tool, by its slice key. */
const TOOL_ACTIONS = {
  imageToPrompt: {
    run: "runImageToPromptTool",
    cancel: "cancelImageToPromptTool",
    patch: "patchImageToPrompt",
  },
  promptEnhance: {
    run: "runPromptEnhanceTool",
    cancel: "cancelPromptEnhanceTool",
    patch: "patchPromptEnhance",
  },
} as const

/**
 * The frame every Prompt Tool shares: model gate, the tool's own `controls`, the Target
 * chips, the run bar (with how much the model has written), and the result surface with
 * Copy and Use in Studio, plus the model's reasoning when it thought first. A tool brings only
 * its inputs and its result editor (`children`); its job state comes from the `tool` slice.
 */
export function PromptToolsPanel({
  tool,
  title,
  description,
  runLabel,
  canRun,
  controls,
  resultTitle,
  emptyText,
  hasResult,
  showTarget = true,
  children,
}: {
  tool: ToolKey
  title: string
  description: string
  runLabel: string
  /** False while the tool lacks its input (no image, no idea yet). */
  canRun: boolean
  controls: ReactNode
  resultTitle: string
  /** Shown in place of the result editor until there is a result or a run. */
  emptyText: string
  /** Whether there is a result to edit; defaults to non-blank result text. */
  hasResult?: boolean
  /** Show the Target chips; off when the tool's current ask doesn't use a target. */
  showTarget?: boolean
  /** The result editor. */
  children: ReactNode
}) {
  const state = useStudioStore((s) => s[tool])
  const actions = TOOL_ACTIONS[tool]
  const run = useStudioStore((s) => s[actions.run])
  const cancel = useStudioStore((s) => s[actions.cancel])
  const patch = useStudioStore((s) => s[actions.patch]) as (
    patch: { target: PromptTargetId } | { thinking: boolean }
  ) => void
  const activeArch = useStudioSelector(selectPromptToolsArch)
  const { sendToStudio } = useToolStudioBridge()
  const {
    busy,
    cancelling,
    status,
    error,
    result,
    negative,
    target,
    thinking,
    progress,
    reasoning,
  } = state
  const showResult = (hasResult ?? Boolean(result.trim())) || busy

  return (
    <ToolPanelChrome title={title} description={description}>
      <ToolModelGate toolLabel={title}>
        <ToolSurface>
          <div className="flex flex-col gap-4 p-4">
            {controls}
            {showTarget ? (
              <ToolChipRow
                label="Target"
                options={promptTargetOptions(
                  activeArch && archLabel(activeArch)
                )}
                value={target}
                onChange={(v) => patch({ target: v })}
                disabled={busy}
              />
            ) : null}
            <ThinkFirstSwitch
              checked={thinking}
              disabled={busy}
              onChange={(next) => patch({ thinking: next })}
            />
            <ToolRunBar
              label={runLabel}
              busy={busy}
              disabled={!canRun}
              cancelling={cancelling}
              status={status}
              error={error}
              progress={progress}
              // The run and the cancel each show their own failure.
              onRun={() => run().catch(() => {})}
              onCancel={() => cancel().catch(() => {})}
            />
          </div>
        </ToolSurface>

        <ToolSurface>
          <ToolSurfaceHeader
            title={resultTitle}
            actions={
              <ToolResultActions
                copyText={result}
                copyDisabled={!result.trim()}
                useInStudioDisabled={!result.trim()}
                onUseInStudio={() => sendToStudio(result, negative)}
              />
            }
          />
          <div className="p-4">
            {showResult ? (
              <>
                {children}
                <ToolReasoning reasoning={reasoning} />
              </>
            ) : (
              <p className="text-sm leading-relaxed text-muted-foreground">
                {emptyText}
              </p>
            )}
          </div>
        </ToolSurface>
      </ToolModelGate>
    </ToolPanelChrome>
  )
}

/**
 * "Think first": the model reasons before it answers. Off by default; saved with the tool's
 * session and sent with each run. Locked while a run is going, which keeps the value it
 * started with.
 */
function ThinkFirstSwitch({
  checked,
  disabled,
  onChange,
}: {
  checked: boolean
  disabled: boolean
  onChange: (checked: boolean) => void
}) {
  const labelId = useId()
  const hintId = useId()
  return (
    <div className="flex items-start justify-between gap-3">
      <div className="flex min-w-0 flex-col gap-0.5">
        <ToolFieldLabel id={labelId}>Think first</ToolFieldLabel>
        <p id={hintId} className="text-xs text-muted-foreground">
          Slower; reasons before answering. Can help with complex images.
        </p>
      </div>
      <Switch
        checked={checked}
        disabled={disabled}
        onCheckedChange={onChange}
        aria-labelledby={labelId}
        aria-describedby={hintId}
      />
    </div>
  )
}
