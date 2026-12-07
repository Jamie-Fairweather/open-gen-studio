"use client"

import { ScaleIcon } from "lucide-react"
import { useState } from "react"
import { LicenseLine } from "@/components/catalog/license-info"
import { useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import { parseChatParts, partsConfirm } from "@/lib/chat/result"
import { threadTurnRunning } from "@/lib/chat/turn-state"
import type { ChatMessage, CommercialUse } from "@/lib/host"

/** A license's commercial terms in a few words, for the license question. */
export function termsWords(terms: CommercialUse | null): string {
  switch (terms) {
    case null:
      return "your own model"
    case "yes":
      return "commercial use allowed"
    case "no":
      return "non-commercial only"
    case "revenueCap":
      return "free under a revenue cap"
    case "unclear":
      return "unclear terms"
  }
}

/** What the license question's yes says in the conversation. */
export function approvalText(blueprintName: string): string {
  return `Yes, use ${blueprintName}.`
}

/** Props for {@link LicenseQuestion}. */
export type LicenseQuestionProps = {
  /** The reply, whose parts may end on the question. */
  message: ChatMessage
}

/**
 * The license question an Edit stopped on: it needs a Blueprint whose terms are stricter
 * than the thread's. While it is the newest message and no turn runs, **Use …** sends the
 * yes, carrying that Blueprint as the message's approval (`approvedBlueprintId`), so the
 * Edit goes ahead on it. Nothing for a message that asks nothing. It is a question for the
 * user, not a note on how the agent worked, so Chat keeps it.
 */
export function LicenseQuestion({ message }: LicenseQuestionProps) {
  const blueprints = useStudioStore((s) => s.blueprints)
  const submit = useStudioStore((s) => s.submitChatMessage)
  const view = useStudioStore((s) => s.chatThreadView)
  const [sending, setSending] = useState(false)
  const confirm =
    message.role === "assistant"
      ? partsConfirm(parseChatParts(message.partsJson))
      : null
  if (!confirm) return null

  const to = blueprints.find((bp) => bp.id === confirm.to)
  const toName = to?.name ?? confirm.to
  const fromName =
    blueprints.find((bp) => bp.id === confirm.from)?.name ?? confirm.from
  const newest =
    view?.thread.id === message.threadId &&
    view.messages.at(-1)?.message.id === message.id
  const answerable =
    newest && message.status === "done" && !threadTurnRunning(view)

  return (
    <div
      role="group"
      aria-label="License question"
      className="flex max-w-120 flex-col items-start gap-2 rounded-lg border border-warning/32 bg-warning/4 px-3 py-2.5"
    >
      <p className="flex items-start gap-2 text-sm leading-relaxed text-foreground">
        <ScaleIcon
          aria-hidden
          className="mt-0.5 size-4 shrink-0 text-warning-foreground"
        />
        <span>
          {`This edit needs ${toName}, whose license is stricter (${termsWords(confirm.toTerms)}) than ${fromName}'s (${termsWords(confirm.fromTerms)}). Use it for this edit?`}
        </span>
      </p>
      <LicenseLine license={to?.license} className="pl-6" />
      {answerable ? (
        <Button
          size="sm"
          className="ml-6"
          disabled={sending}
          onClick={async () => {
            setSending(true)
            // submitChatMessage shows its own failure.
            const sent = await submit({
              text: approvalText(toName),
              images: [],
              approvedBlueprintId: confirm.to,
            })
            if (!sent) setSending(false)
          }}
        >
          Use {toName}
        </Button>
      ) : null}
    </div>
  )
}
