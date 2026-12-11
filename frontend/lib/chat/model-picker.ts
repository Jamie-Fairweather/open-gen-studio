import { isInstalled } from "@/lib/blueprint-helpers"
import type { Blueprint } from "@/lib/host"
import { editBlueprints, editSupported, type EditBlueprint } from "@/lib/vary"

/**
 * What the Chat composer's Blueprint picker lists: every image Blueprint that can edit,
 * installed or not, Official and Mine alike, so one can be found and installed from Chat.
 * The same "can edit" rule as the host's (`chat/choice/edit.rs`, kept in step by
 * `edit_support.json`). Only an installed one can be saved to a chat
 * ({@link chatPickable}); the host refuses any other.
 */
export function chatPickerBlueprints(
  blueprints: readonly Blueprint[]
): Blueprint[] {
  return blueprints.filter(
    (bp) => bp.category === "image" && editSupported(bp.arch, bp.flowType)
  )
}

/**
 * Whether Blueprint `id` can be saved to a chat now: the picker lists it
 * ({@link chatPickerBlueprints}) and it is installed. One that isn't installed yet
 * installs first, as in Studio.
 */
export function chatPickable(
  blueprints: readonly Blueprint[],
  id: string
): boolean {
  const bp = chatPickerBlueprints(blueprints).find((b) => b.id === id)
  return bp !== undefined && isInstalled(bp)
}

/**
 * The Blueprints a chat can be on: the installed image Blueprints that can edit, Official
 * and Mine alike, by name and in Catalog order. What a new chat starts with comes from
 * these ({@link newChatBlueprintId}).
 */
export function chatModelOptions(
  blueprints: readonly Blueprint[]
): EditBlueprint[] {
  return editBlueprints(blueprints)
}

/**
 * The Blueprint a new chat starts with, for the picker to show while no chat is open: the
 * last Blueprint picked in Chat (`lastPick`) while it is listed, else the Image tab's
 * (`imageTab`) when it is listed, else the first listed, else the Image tab's. The host
 * makes the same choice when it starts the chat (`chat/choice/picker.rs
 * new_thread_blueprint`); this only says it ahead of time.
 */
export function newChatBlueprintId(
  options: readonly EditBlueprint[],
  lastPick: string | null,
  imageTab: string | null
): string | null {
  const listed = (id: string | null): id is string =>
    id !== null && options.some((o) => o.id === id)
  const tab = imageTab?.trim() ? imageTab : null
  if (listed(lastPick)) return lastPick
  if (listed(tab)) return tab
  return options[0]?.id ?? tab
}
