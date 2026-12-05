"use client"

import { DownloadIcon, PencilIcon } from "lucide-react"
import { MenuGroup, MenuGroupLabel, MenuItem } from "@/components/ui/menu"
import { controlNetArchList } from "@/lib/controlnet"
import { editArchList, type EditBlueprint } from "@/lib/vary"

/**
 * What the active Blueprint can do with an image, so the gallery tile menu and the
 * image viewer offer (and grey out) the same actions.
 */
export type ImageActionSupport = {
  /** The active Blueprint edits a picture from the prompt's words (Edit mode). */
  canEdit: boolean
  /** Installed Blueprints that can edit, offered while the active one can't. */
  editBlueprints: readonly EditBlueprint[]
  /** The active Blueprint can repaint part of a picture (inpaint and outpaint). */
  canInpaint: boolean
  /** The active Blueprint takes a control image (ControlNet). */
  canUseAsControl: boolean
}

/** Every image action is open: for callers that don't say what the Blueprint can do. */
export const ALL_IMAGE_ACTIONS: ImageActionSupport = {
  canEdit: true,
  editBlueprints: [],
  canInpaint: true,
  canUseAsControl: true,
}

/** Why Inpaint is greyed out. */
export const INPAINT_UNAVAILABLE = "This Blueprint can't inpaint or outpaint."

/** Why Use as control image is greyed out, naming the Blueprints that can. */
export function controlUnavailable(): string {
  return `This Blueprint takes no control image. ${controlNetArchList()} Blueprints do.`
}

/** The tooltip on an Edit control that offers other Blueprints. */
export const EDIT_ELSEWHERE = "This Blueprint can't edit: pick one that can"

/**
 * Menu items for Edit when the active Blueprint can't edit: the installed
 * Blueprints that can (picking one switches to it and edits), or, with none,
 * a line saying so and a way to install one.
 */
export function EditBlueprintItems({
  blueprints,
  onPick,
  onInstall,
}: {
  blueprints: readonly EditBlueprint[]
  onPick: (blueprintId: string) => void
  onInstall?: () => void
}) {
  if (blueprints.length === 0) {
    return (
      <MenuGroup>
        <MenuGroupLabel className="max-w-64">
          No installed Blueprint can edit. {editArchList()} Blueprints can.
        </MenuGroupLabel>
        {onInstall ? (
          <MenuItem onClick={onInstall}>
            <DownloadIcon aria-hidden />
            Install one…
          </MenuItem>
        ) : null}
      </MenuGroup>
    )
  }
  return (
    <MenuGroup>
      <MenuGroupLabel>Edit with</MenuGroupLabel>
      {blueprints.map((bp) => (
        <MenuItem key={bp.id} onClick={() => onPick(bp.id)}>
          <PencilIcon aria-hidden />
          {bp.name}
        </MenuItem>
      ))}
    </MenuGroup>
  )
}
