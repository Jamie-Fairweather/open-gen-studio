"use client"

import type { ReactNode } from "react"
import { selectPromptToolsArch } from "@/components/studio/selectors"
import type { ToolKey } from "@/components/studio/slices/tools"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { ToolModelGate } from "@/components/tools/tool-model-gate"
import { ToolPanelChrome } from "@/components/tools/tool-panel-chrome"
import { ToolResultActions } from "@/components/tools/tool-result-actions"
import { ToolRunBar } from "@/components/tools/tool-run-bar"
import {
  ToolChipRow,
  ToolSurface,
  ToolSurfaceHeader,
} from "@/components/tools/tool-shell"
import { useToolStudioBridge } from "@/components/tools/use-tool-studio-bridge"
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
 * chips, the run bar, and the result surface with Copy and Use in Studio. A tool brings only
 * its inputs and its result editor (`children`); its job state comes from the `tool` slice.
 */
export function PromptToolsPanel({
  tool,
  title,
  description,
  providerId,
  runLabel,
  canRun,
  controls,
  resultTitle,
  emptyText,
  hasResult,
  children,
}: {
  tool: ToolKey
  title: string
  description: string
  /** The model the tool needs (`ToolModelGate`). */
  providerId: string
  runLabel: string
  /** False while the tool lacks its input (no image, no idea yet). */
  canRun: boolean
  controls: ReactNode
  resultTitle: string
  /** Shown in place of the result editor until there is a result or a run. */
  emptyText: string
  /** Whether there is a result to edit; defaults to non-blank result text. */
  hasResult?: boolean
  /** The result editor. */
  children: ReactNode
}) {
  const state = useStudioStore((s) => s[tool])
  const actions = TOOL_ACTIONS[tool]
  const run = useStudioStore((s) => s[actions.run])
  const cancel = useStudioStore((s) => s[actions.cancel])
  const patch = useStudioStore((s) => s[actions.patch]) as (patch: {
    target: PromptTargetId
  }) => void
  const activeArch = useStudioSelector(selectPromptToolsArch)
  const { sendToStudio } = useToolStudioBridge()
  const { busy, cancelling, status, error, result, negative, target } = state
  const showResult = (hasResult ?? Boolean(result.trim())) || busy

  return (
    <ToolPanelChrome title={title} description={description}>
      <ToolModelGate providerId={providerId} toolLabel={title}>
        <ToolSurface>
          <div className="flex flex-col gap-4 p-4">
            {controls}
            <ToolChipRow
              label="Target"
              options={promptTargetOptions(activeArch && archLabel(activeArch))}
              value={target}
              onChange={(v) => patch({ target: v })}
              disabled={busy}
            />
            <ToolRunBar
              label={runLabel}
              busy={busy}
              disabled={!canRun}
              cancelling={cancelling}
              status={status}
              error={error}
              onRun={() => void run()}
              onCancel={() => void cancel()}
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
              children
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
