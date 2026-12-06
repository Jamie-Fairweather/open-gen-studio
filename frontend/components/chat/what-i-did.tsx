"use client"

import { ChevronRightIcon, ScaleIcon } from "lucide-react"
import { useState, type ReactNode } from "react"
import { LicenseBadge, LicenseLine } from "@/components/catalog/license-info"
import { useStudioStore } from "@/components/studio/store"
import { ToolReasoning } from "@/components/tools/tool-reasoning"
import { Button } from "@/components/ui/button"
import {
  callArgument,
  keptNote,
  parseChatParts,
  partsConfirm,
  partsReasoning,
  resultLine,
  sentPrompt,
  toolLabel,
  toolSteps,
  type ToolStep,
} from "@/lib/chat/result"
import { threadTurnRunning } from "@/lib/chat/turn-state"
import type {
  Blueprint,
  ChatMessage,
  ChatMessageView,
  CommercialUse,
  ConfirmPart,
} from "@/lib/host"

/** The look of a fold's summary row, as Show reasoning has it. */
const SUMMARY =
  "flex min-h-9 cursor-pointer list-none items-center gap-1.5 px-3 text-xs font-medium text-muted-foreground select-none hover:text-foreground [&::-webkit-details-marker]:hidden"

/** The fold's chevron, turning as it opens. */
function Chevron() {
  return (
    <ChevronRightIcon
      aria-hidden
      className="size-3.5 shrink-0 transition-transform group-open:rotate-90 motion-reduce:transition-none"
    />
  )
}

/** A Blueprint's name, from the list; its id when it isn't installed any more. */
function blueprintName(blueprints: Blueprint[], id: string): string {
  return blueprints.find((bp) => bp.id === id)?.name ?? id
}

/** One labelled line of a step's fold. */
function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-3xs font-medium tracking-label text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="text-xs leading-relaxed break-words whitespace-pre-wrap text-foreground select-text">
        {children}
      </dd>
    </div>
  )
}

/**
 * One tool call's fold: the tool and what came of it, and inside, the Blueprint it ran on
 * (with its license when the host switched from the thread's Blueprint), the prompt it
 * sent, and the result.
 */
function StepFold({
  step,
  blueprints,
  threadBlueprintId,
}: {
  step: ToolStep
  blueprints: Blueprint[]
  threadBlueprintId: string | null
}) {
  const label = toolLabel(step.tool)
  const line = resultLine(step.result)
  const bpId = step.result?.blueprintId ?? null
  const bp = bpId ? blueprints.find((b) => b.id === bpId) : undefined
  // A thread with no Blueprint of its own lets the host pick one per step: nothing to
  // switch from.
  const switched =
    bpId !== null && threadBlueprintId !== null && bpId !== threadBlueprintId
  const prompt = sentPrompt(step.call)
  const area = callArgument(step.call, "area")
  const kept = keptNote(step.result)

  return (
    <details className="group rounded-md border border-border">
      <summary className={SUMMARY}>
        <Chevron />
        <span className="text-foreground">{label}</span>
        <span aria-hidden>·</span>
        <span className="min-w-0 truncate">{line}</span>
        {switched ? (
          <LicenseBadge
            license={bp?.license}
            tooltip={false}
            className="ml-auto shrink-0"
          />
        ) : null}
      </summary>
      <dl className="flex flex-col gap-2 border-t border-border px-3 py-2">
        <Row label="Tool">{label}</Row>
        {bpId ? (
          <Row label="Blueprint">
            {blueprintName(blueprints, bpId)}
            {switched ? (
              <span className="text-muted-foreground">
                {" "}
                (switched for this step)
              </span>
            ) : null}
            {switched ? (
              <span className="mt-1 flex flex-col items-start gap-1">
                <LicenseBadge license={bp?.license} />
                <LicenseLine license={bp?.license} className="text-3xs" />
              </span>
            ) : null}
          </Row>
        ) : null}
        {area ? <Row label="Area">{area}</Row> : null}
        {prompt ? <Row label="Prompt sent">{prompt}</Row> : null}
        <Row label="Result">
          {line}
          {kept ? (
            <span className="block text-muted-foreground">
              Keep untouched areas: {kept}
            </span>
          ) : null}
        </Row>
      </dl>
    </details>
  )
}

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

/**
 * The license question an Edit stopped on: it needs a Blueprint whose terms are stricter
 * than the thread's. While it is the newest message and no turn runs, **Use …** sends the
 * yes, carrying that Blueprint as the message's approval (`approvedBlueprintId`), so the
 * Edit goes ahead on it.
 */
function LicenseConfirm({
  message,
  confirm,
  blueprints,
}: {
  message: ChatMessage
  confirm: ConfirmPart
  blueprints: Blueprint[]
}) {
  const submit = useStudioStore((s) => s.submitChatMessage)
  const view = useStudioStore((s) => s.chatThreadView)
  const [sending, setSending] = useState(false)
  const to = blueprints.find((bp) => bp.id === confirm.to)
  const toName = to?.name ?? confirm.to
  const fromName = blueprintName(blueprints, confirm.from)
  const newest =
    view?.thread.id === message.threadId &&
    view.messages.at(-1)?.message.id === message.id
  const answerable =
    newest && message.status === "done" && !threadTurnRunning(view)

  return (
    <div
      role="group"
      aria-label="License question"
      className="flex flex-col items-start gap-2 rounded-lg border border-warning/32 bg-warning/4 px-3 py-2.5"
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

/** Props for {@link WhatIDid}. */
export type WhatIDidProps = {
  /** The message, with its place among its versions and its pictures. */
  view: ChatMessageView
}

/**
 * How a reply explains itself, under its words and pictures: a **What I did** fold with
 * one fold per tool call, a **Show reasoning** fold when the model thought first, and the
 * license question when an Edit waits for the user's yes. Nothing for the user's own
 * messages, or a reply that did none of these.
 */
export function WhatIDid({ view }: WhatIDidProps) {
  const { message } = view
  const blueprints = useStudioStore((s) => s.blueprints)
  const threadBlueprintId = useStudioStore((s) =>
    s.chatThreadView?.thread.id === message.threadId
      ? s.chatThreadView.settings.blueprintId
      : null
  )
  if (message.role !== "assistant") return null
  const parts = parseChatParts(message.partsJson)
  const steps = toolSteps(parts)
  const reasoning = partsReasoning(parts)
  const confirm = partsConfirm(parts)
  if (steps.length === 0 && !reasoning && !confirm) return null

  return (
    <div className="flex flex-col gap-2">
      {confirm ? (
        <LicenseConfirm
          message={message}
          confirm={confirm}
          blueprints={blueprints}
        />
      ) : null}
      {steps.length > 0 ? (
        <details className="group/did rounded-lg border border-border">
          <summary className={SUMMARY}>
            <ChevronRightIcon
              aria-hidden
              className="size-3.5 shrink-0 transition-transform group-open/did:rotate-90 motion-reduce:transition-none"
            />
            What I did
          </summary>
          <ol className="flex flex-col gap-1.5 border-t border-border p-2">
            {steps.map((step, i) => (
              <li key={i}>
                <StepFold
                  step={step}
                  blueprints={blueprints}
                  threadBlueprintId={threadBlueprintId}
                />
              </li>
            ))}
          </ol>
        </details>
      ) : null}
      {reasoning ? (
        // The fold brings its own top margin for where Tools shows it; here the stack's
        // gap spaces it.
        <div className="[&>details]:mt-0">
          <ToolReasoning reasoning={reasoning} />
        </div>
      ) : null}
    </div>
  )
}
