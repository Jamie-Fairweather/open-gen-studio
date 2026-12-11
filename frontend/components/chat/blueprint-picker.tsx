"use client"

import { useEffect, useState } from "react"
import { BlueprintButton } from "@/components/catalog/blueprint-button"
import { BlueprintPickerDialog } from "@/components/catalog/blueprint-picker-dialog"
import {
  selectInstallingId,
  selectInstallQueue,
} from "@/components/studio/selectors"
import { selectImageTabBlueprintId } from "@/components/studio/slices/chat"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import {
  chatModelOptions,
  chatPickerBlueprints,
  newChatBlueprintId,
} from "@/lib/chat/model-picker"
import {
  bytesToGb,
  soleInstalledOfficialBlueprintId,
  vramBytesFromGpu,
} from "@/lib/first-run"

/**
 * The Blueprint the button shows: the open thread's, or, with no thread open, the one a
 * new chat starts with. Undefined while the open thread is still loading.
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

/** Props for {@link ChatBlueprintPicker}. */
export type ChatBlueprintPickerProps = {
  /** A turn is running in the thread on screen: it keeps its Blueprint until it ends. */
  running: boolean
}

/**
 * The Blueprint button in the Chat composer, next to Thinking: Studio's prompt-bar button
 * ({@link BlueprintButton}) showing the Blueprint the open chat makes and edits pictures
 * with, or the one a new chat starts with. It opens Studio's Blueprint picker
 * (`BlueprintPickerDialog`) listing every image Blueprint that can edit, installed or not
 * (`chatPickerBlueprints`), with the same install, queued and uninstall buttons and the
 * same token and licence dialogs.
 *
 * Selecting an installed one saves it to the chat from the next message on, and new chats
 * start with it. Selecting one that isn't installed marks it selected, as in Studio: it
 * installs first, and is saved to the chat once it is (`settleChatBlueprintPick`). An
 * older chat on a Blueprint that can't edit shows that Blueprint's name until another is
 * picked; it never changes on its own.
 */
export function ChatBlueprintPicker({ running }: ChatBlueprintPickerProps) {
  const blueprints = useStudioStore((s) => s.blueprints)
  const threadId = useStudioStore((s) => s.activeChatThreadId)
  const wanted = useStudioStore((s) => s.chatBlueprintWanted)
  const choose = useStudioStore((s) => s.chooseChatBlueprint)
  const settle = useStudioStore((s) => s.settleChatBlueprintPick)
  const install = useStudioStore((s) => s.handleInstallBlueprint)
  const uninstall = useStudioStore((s) => s.handleUninstallBlueprint)
  const sizesProbing = useStudioStore((s) => s.sizesProbing)
  const gpu = useStudioStore((s) => s.gpu)
  const installingId = useStudioSelector(selectInstallingId)
  const installQueue = useStudioSelector(selectInstallQueue)
  const shown = useShownBlueprintId()
  const [open, setOpen] = useState(false)
  const [picking, setPicking] = useState(false)

  // A pick that waited for its install is saved once it is installed. Not while a turn
  // runs: the host refuses a change then, so it waits for the turn to end.
  useEffect(() => {
    if (!wanted || running) return
    // settleChatBlueprintPick shows its own failure.
    settle().catch(() => {})
  }, [wanted, running, blueprints, threadId, settle])

  const nameOf = (id: string | null) =>
    id === null ? null : (blueprints.find((bp) => bp.id === id)?.name ?? id)
  const selectedId =
    wanted && wanted.threadId === threadId
      ? wanted.blueprintId
      : (shown ?? null)

  return (
    <>
      <BlueprintButton
        name={nameOf(shown ?? null)}
        onClick={() => setOpen(true)}
        disabled={running || picking || shown === undefined}
      />
      <BlueprintPickerDialog
        open={open}
        onOpenChange={setOpen}
        blueprints={chatPickerBlueprints(blueprints)}
        selectedId={selectedId}
        installingId={installingId}
        queuedIds={installQueue}
        sizesProbing={sizesProbing}
        vramGb={bytesToGb(vramBytesFromGpu(gpu))}
        soleOfficialId={soleInstalledOfficialBlueprintId(blueprints)}
        onSelect={(id) => {
          setPicking(true)
          // chooseChatBlueprint shows its own failure.
          choose(id)
            .catch(() => {})
            .finally(() => setPicking(false))
        }}
        onInstall={(id) => {
          // The install shows its own failure, and its token or licence dialog.
          install(id).catch(() => {})
        }}
        onUninstall={(id) => {
          // The uninstall shows its own outcome and failure.
          uninstall(id).catch(() => {})
        }}
      />
    </>
  )
}
