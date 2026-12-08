"use client"

import { CheckIcon, MaximizeIcon } from "lucide-react"
import { LicenseLine } from "@/components/catalog/license-info"
import { selectUpscaleBusyIds } from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import { parseChatParts, partsInstallUpscaler } from "@/lib/chat/result"
import type { ChatMessage } from "@/lib/host"

/** Props for {@link InstallUpscaler}. */
export type InstallUpscalerProps = {
  /** The reply, whose parts may name an upscaler to install. */
  message: ChatMessage
}

/**
 * The Install card an upscale stopped on: no upscaler was installed, so the reply names the
 * one to get. **Install** starts the same Catalog install as Image mode's Refine
 * (`beginUpscaleInstall`), and the card follows it until the upscaler is ready; then the
 * user asks again. The agent can't install anything itself, so the button is the only way
 * from the chat. Nothing for a message that names no upscaler.
 */
export function InstallUpscaler({ message }: InstallUpscalerProps) {
  const models = useStudioStore((s) => s.upscaleModels)
  const install = useStudioStore((s) => s.beginUpscaleInstall)
  const busyIds = useStudioSelector(selectUpscaleBusyIds)
  const part =
    message.role === "assistant"
      ? partsInstallUpscaler(parseChatParts(message.partsJson))
      : null
  if (!part) return null

  const model = models.find((m) => m.id === part.modelId)
  const name = model?.name ?? part.name
  const ready = model?.ready === true
  const busy = busyIds.includes(part.modelId)

  return (
    <div
      role="group"
      aria-label="Install an upscaler"
      className="flex max-w-120 flex-col items-start gap-2 rounded-lg border border-border bg-muted/40 px-3 py-2.5"
    >
      <p className="flex items-start gap-2 text-sm leading-relaxed text-foreground">
        {ready ? (
          <CheckIcon
            aria-hidden
            className="mt-0.5 size-4 shrink-0 text-success-foreground"
          />
        ) : (
          <MaximizeIcon
            aria-hidden
            className="mt-0.5 size-4 shrink-0 text-muted-foreground"
          />
        )}
        <span>
          {ready
            ? `${name} is installed. Ask again to make the picture bigger.`
            : `Making a picture bigger needs an upscaler. Install ${name}, then ask again.`}
        </span>
      </p>
      {ready ? null : (
        <>
          <LicenseLine license={model?.license} className="pl-6" />
          <Button
            size="sm"
            className="ml-6"
            disabled={busy}
            onClick={() => {
              // beginUpscaleInstall shows its own failure.
              install(part.modelId).catch(() => {})
            }}
          >
            {busy ? "Installing…" : `Install ${name}`}
          </Button>
        </>
      )}
    </div>
  )
}
