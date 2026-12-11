import type { Blueprint } from "@/lib/host"
import { editBlueprints, type EditBlueprint } from "@/lib/vary"

/**
 * What the Chat composer's model picker lists: the installed image Blueprints that can edit,
 * Official and Mine alike, by name and in Catalog order. The same "can edit" rule as the
 * host's (`chat/choice/edit.rs`, kept in step by `edit_support.json`), which refuses any
 * other pick.
 */
export function chatModelOptions(
  blueprints: readonly Blueprint[]
): EditBlueprint[] {
  return editBlueprints(blueprints)
}

/**
 * The Blueprint a new chat starts with, for the picker to show while no chat is open: the
 * last model picked in Chat (`lastPick`) while it is listed, else the Image tab's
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
