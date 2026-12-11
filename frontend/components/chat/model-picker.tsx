"use client"

import { useEffect, useState } from "react"
import { selectImageTabBlueprintId } from "@/components/studio/slices/chat"
import { useStudioStore } from "@/components/studio/store"
import {
  Select,
  SelectItem,
  SelectPopup,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { chatModelOptions, newChatBlueprintId } from "@/lib/chat/model-picker"
import { getChatEditInstall, type InstallModelPart } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { InstallModelCard } from "./install-model"

/** One toast for a failed install lookup, so a retry replaces it. */
const INSTALL_TOAST_ID = "chat-edit-install"

/** What the picker says when no installed Blueprint can edit. */
export const NO_EDIT_MODEL = "No model that can edit"

/**
 * The Blueprint the picker shows: the open thread's, or, with no thread open, the one a new
 * chat starts with. Undefined while the open thread is still loading.
 */
function useShownBlueprintId(): string | null | undefined {
  const blueprints = useStudioStore((s) => s.blueprints)
  const threadId = useStudioStore((s) => s.activeChatThreadId)
  const view = useStudioStore((s) => s.chatThreadView)
  const lastPick = useStudioStore((s) => s.chatLastBlueprintId)
  const imageTab = useStudioStore(selectImageTabBlueprintId)
  if (threadId === null) {
    return newChatBlueprintId(chatModelOptions(blueprints), lastPick, imageTab)
  }
  return view?.thread.id === threadId ? view.settings.blueprintId : undefined
}

/** Props for {@link ChatModelPicker}. */
export type ChatModelPickerProps = {
  /** A turn is running in the thread on screen: it keeps its model until it ends. */
  running: boolean
}

/**
 * The model picker in the Chat composer, next to Thinking: the Blueprint the open chat
 * makes and edits pictures with, or the one a new chat starts with. It lists only the
 * installed image Blueprints that can edit, by name. A pick applies from the next message
 * on and becomes what new chats start with. An older chat on a Blueprint that can't edit
 * shows that Blueprint's name until another is picked; it never changes on its own. With
 * none installed that can edit it says so, and {@link ChatModelInstall} offers one.
 */
export function ChatModelPicker({ running }: ChatModelPickerProps) {
  const blueprints = useStudioStore((s) => s.blueprints)
  const pick = useStudioStore((s) => s.pickChatBlueprint)
  const shown = useShownBlueprintId()
  const [picking, setPicking] = useState(false)
  const options = chatModelOptions(blueprints)

  if (options.length === 0) {
    return (
      <span className="truncate text-xs text-muted-foreground">
        {NO_EDIT_MODEL}
      </span>
    )
  }

  const nameOf = (id: string | null) =>
    id === null ? null : (blueprints.find((bp) => bp.id === id)?.name ?? id)

  return (
    <Select<string>
      value={shown ?? null}
      disabled={running || picking || shown === undefined}
      onValueChange={(id) => {
        if (id === null || id === shown) return
        setPicking(true)
        // pickChatBlueprint shows its own failure.
        pick(id)
          .catch(() => {})
          .finally(() => setPicking(false))
      }}
    >
      <SelectTrigger
        size="sm"
        aria-label="Model"
        className="w-auto max-w-52 min-w-0 border-transparent bg-transparent text-xs shadow-none dark:bg-transparent"
      >
        <SelectValue placeholder="Pick a model">{nameOf}</SelectValue>
      </SelectTrigger>
      <SelectPopup alignItemWithTrigger={false} side="top">
        {options.map((bp) => (
          <SelectItem key={bp.id} value={bp.id}>
            {bp.name}
          </SelectItem>
        ))}
      </SelectPopup>
    </Select>
  )
}

/**
 * The Install card the composer shows when no installed Blueprint can edit: the one an
 * Edit would offer (#476), picked by the host with the same licence and VRAM rules. Once
 * it is installed the picker lists it and the card goes. Nothing when one that can edit is
 * installed, or the Catalog lists none.
 */
export function ChatModelInstall() {
  const blueprints = useStudioStore((s) => s.blueprints)
  const threadId = useStudioStore((s) => s.activeChatThreadId)
  const none = chatModelOptions(blueprints).length === 0
  const [offer, setOffer] = useState<{
    threadId: string | null
    part: InstallModelPart | null
  } | null>(null)

  useEffect(() => {
    if (!none) return
    let live = true
    getChatEditInstall(threadId)
      .then((part) => {
        if (live) setOffer({ threadId, part })
      })
      .catch((e: unknown) => {
        // The picker still says no model can edit, and an Edit offers one in the chat.
        if (live) {
          notifyHostError(e, "Couldn't find a model to install", {
            id: INSTALL_TOAST_ID,
          })
        }
      })
    return () => {
      live = false
    }
  }, [none, threadId])

  const part = none && offer?.threadId === threadId ? offer.part : null
  if (!part) return null
  return (
    <div className="px-4 pt-3">
      <InstallModelCard part={part} />
    </div>
  )
}
