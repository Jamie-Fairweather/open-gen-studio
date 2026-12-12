"use client"

import { useState } from "react"
import { TriangleAlertIcon } from "lucide-react"
import { LicenseNote } from "@/components/catalog/license-info"
import { FirstRunHostErrorAlert } from "@/components/shell/first-run-error-alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { pickChatModelId } from "@/lib/first-run"
import { formatBytes } from "@/lib/format"
import type { PromptToolsModelId, PromptToolsModels } from "@/lib/host"
import { recommendedBadge, smallGpuWarning } from "@/lib/prompt-tools-models"
import { OptionCard } from "./option-card"
import { FirstRunStepFrame, useStageBusy } from "./step-frame"

/**
 * Chat model step (Chat mode on): pick the model Chat talks with, Qwen3.5 9B or 4B, each
 * with its download size and GPU memory need from the host's Prompt Tools model list. The
 * one the host recommends for this GPU starts picked. It can't be skipped: Continue needs
 * a pick, and the model downloads with the Blueprint on Install. A list that failed to
 * load shows its error with Retry.
 */
export function ChatModelStep({
  models,
  loadError,
  selectedId,
  onSelect,
  onRetry,
  onContinue,
  onBack,
}: {
  /** The Prompt Tools model list; null until it has loaded. */
  models: PromptToolsModels | null
  /** Why the list couldn't be loaded, or null. */
  loadError: string | null
  /** The user's pick so far; null shows the recommended model as picked. */
  selectedId: PromptToolsModelId | null
  onSelect: (id: PromptToolsModelId) => void
  /** Load the list again; resolves once it is done (whether or not it worked). */
  onRetry: () => Promise<void>
  /** Go on to Install with the model shown as picked. */
  onContinue: (id: PromptToolsModelId) => void
  onBack: () => void
}) {
  const stageBusy = useStageBusy()
  const [retrying, setRetrying] = useState(false)
  const choice = pickChatModelId(models, selectedId)
  const vramBytes = models?.vramBytes ?? null
  const chosen = models?.models.find((m) => m.id === choice) ?? null

  async function retry() {
    setRetrying(true)
    try {
      await onRetry()
    } finally {
      setRetrying(false)
    }
  }

  return (
    <FirstRunStepFrame
      step="chat-model"
      title="Choose your chat model"
      onBack={onBack}
      primary={
        <Button
          type="button"
          disabled={!choice || stageBusy}
          onClick={() => {
            if (choice) onContinue(choice)
          }}
        >
          Continue
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-center text-sm text-muted-foreground">
          Chat talks with this model, right here on your PC. It downloads with
          your Blueprint.
          <br />
          Image to Prompt and Prompt Enhancer use it too.
        </p>
        {models ? (
          <div className="flex flex-col gap-2">
            {models.models.map((model) => {
              const warning = smallGpuWarning(model, vramBytes)
              return (
                <OptionCard
                  key={model.id}
                  selected={model.id === choice}
                  onSelect={() => onSelect(model.id)}
                >
                  <span className="flex flex-wrap items-center gap-2">
                    <span className="font-medium text-foreground">
                      {model.name}
                    </span>
                    {model.recommended ? (
                      <Badge variant="success" className="rounded-md text-3xs">
                        {recommendedBadge(vramBytes)}
                      </Badge>
                    ) : null}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {formatBytes(model.downloadBytes)} download · needs about{" "}
                    {model.vramGb} GB of GPU memory
                  </span>
                  {warning ? (
                    <span className="flex items-start gap-1.5 text-xs text-warning-foreground">
                      <TriangleAlertIcon
                        className="mt-px size-3.5 shrink-0"
                        aria-hidden
                      />
                      {warning}
                    </span>
                  ) : null}
                </OptionCard>
              )
            })}
            {vramBytes == null ? (
              <p className="text-xs text-muted-foreground">
                We couldn&apos;t read your GPU memory, so the smaller model is
                recommended.
              </p>
            ) : null}
            <LicenseNote license={chosen?.license} />
          </div>
        ) : loadError ? (
          <div className="flex flex-col items-center gap-3">
            <FirstRunHostErrorAlert
              error={loadError}
              fallbackTitle="Could not load the chat models"
            />
            <Button
              type="button"
              variant="outline"
              disabled={retrying || stageBusy}
              onClick={() => {
                // The retry shows its own failure (loadError).
                retry().catch(() => {})
              }}
            >
              {retrying ? "Retrying…" : "Retry"}
            </Button>
          </div>
        ) : (
          <div className="flex items-center justify-center gap-2 py-6 text-sm text-muted-foreground">
            <Spinner className="size-4" />
            Checking the chat models…
          </div>
        )}
      </div>
    </FirstRunStepFrame>
  )
}
