"use client"

import type { Menu as MenuPrimitive } from "@base-ui/react/menu"
import {
  BrushIcon,
  ClipboardIcon,
  DownloadIcon,
  FolderOpenIcon,
  ImageIcon,
  PencilIcon,
  ScalingIcon,
  ScanIcon,
  ScissorsIcon,
  ShuffleIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
  TypeIcon,
} from "lucide-react"
import type { ReactNode } from "react"
import {
  Menu,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuPopup,
  MenuSeparator,
  MenuSub,
  MenuSubPopup,
  MenuSubTrigger,
} from "@/components/ui/menu"
import { parseGalleryRecipe, type GalleryItem } from "@/lib/host"
import {
  ALL_IMAGE_ACTIONS,
  EditBlueprintItems,
  INPAINT_UNAVAILABLE,
  controlUnavailable,
  type ImageActionSupport,
} from "./image-actions"

/**
 * What a gallery image's menu (the tile's ⋯ button and right-click) can do. A
 * missing optional action leaves its item out; the rest are always offered.
 */
export type GalleryMenuActions = {
  /** Hides the image at once; the store owns the Undo toast and the real delete. */
  onDelete: (id: string) => void
  onCopy: (id: string) => void | Promise<void>
  /** Show image `id` in the file manager (Show in Explorer). */
  onReveal: (id?: string) => void | Promise<void>
  onReusePrompt: (item: GalleryItem) => void
  onReuseSettings: (item: GalleryItem) => void
  onImageToPrompt?: (item: GalleryItem) => void
  /** Upscale or refine an image without generating it again. */
  onUpscale?: (item: GalleryItem) => void
  /** Save a copy with only the subject kept (a see-through background). */
  onRemoveBackground?: (item: GalleryItem) => void
  /** Start the next Generate from an image (Vary). */
  onVary?: (item: GalleryItem) => void
  /**
   * Edit an image (start from it in Edit mode). With `blueprintId`, switch to that
   * edit-capable Blueprint first: offered when the active one can't edit.
   */
  onEdit?: (item: GalleryItem, blueprintId?: string) => void
  /** Inpaint or outpaint an image: start from it and open the mask editor. */
  onInpaint?: (item: GalleryItem) => void
  /** Steer the next Generate with an image (ControlNet). */
  onUseAsControl?: (item: GalleryItem) => void
  /** Save one image under a name and folder the user chooses. */
  onSaveAs?: (id: string) => void | Promise<void>
  /** Offer to install a Blueprint that can edit, when none is installed. */
  onInstallEditBlueprint?: () => void
  /** What the active Blueprint can do; unsaid, every action is open. */
  imageActions?: ImageActionSupport
}

/** A disabled item's label with the reason under it (a disabled item gets no hover). */
function Unavailable({ label, reason }: { label: string; reason: string }) {
  return (
    <span className="flex min-w-0 flex-col">
      <span>{label}</span>
      <span className="max-w-60 text-xs text-muted-foreground">{reason}</span>
    </span>
  )
}

/** The grouped items of one image's menu: Create, Prompt, File, then Delete. */
function GalleryItemMenuItems({
  item,
  actions,
}: {
  item: GalleryItem
  actions: GalleryMenuActions
}) {
  const recipe = parseGalleryRecipe(item)
  const support = actions.imageActions ?? ALL_IMAGE_ACTIONS
  const {
    onVary,
    onEdit,
    onInpaint,
    onUpscale,
    onRemoveBackground,
    onUseAsControl,
    onImageToPrompt,
    onSaveAs,
  } = actions
  const create: ReactNode[] = []
  if (onVary)
    create.push(
      <MenuItem key="vary" onClick={() => onVary(item)}>
        <ShuffleIcon aria-hidden />
        Vary
      </MenuItem>
    )
  if (onEdit)
    create.push(
      support.canEdit ? (
        <MenuItem key="edit" onClick={() => onEdit(item)}>
          <PencilIcon aria-hidden />
          Edit
        </MenuItem>
      ) : (
        <MenuSub key="edit">
          <MenuSubTrigger>
            <PencilIcon aria-hidden />
            Edit
          </MenuSubTrigger>
          <MenuSubPopup>
            <EditBlueprintItems
              blueprints={support.editBlueprints}
              onPick={(id) => onEdit(item, id)}
              onInstall={actions.onInstallEditBlueprint}
            />
          </MenuSubPopup>
        </MenuSub>
      )
    )
  if (onInpaint)
    create.push(
      <MenuItem
        key="inpaint"
        disabled={!support.canInpaint}
        onClick={() => onInpaint(item)}
      >
        <BrushIcon aria-hidden />
        {support.canInpaint ? (
          "Inpaint"
        ) : (
          <Unavailable label="Inpaint" reason={INPAINT_UNAVAILABLE} />
        )}
      </MenuItem>
    )
  if (onUpscale)
    create.push(
      <MenuItem key="upscale" onClick={() => onUpscale(item)}>
        <ScalingIcon aria-hidden />
        Upscale or refine
      </MenuItem>
    )
  if (onRemoveBackground)
    create.push(
      <MenuItem key="background" onClick={() => onRemoveBackground(item)}>
        <ScissorsIcon aria-hidden />
        Remove background
      </MenuItem>
    )
  if (onUseAsControl)
    create.push(
      <MenuItem
        key="control"
        disabled={!support.canUseAsControl}
        onClick={() => onUseAsControl(item)}
      >
        <ScanIcon aria-hidden />
        {support.canUseAsControl ? (
          "Use as control image"
        ) : (
          <Unavailable
            label="Use as control image"
            reason={controlUnavailable()}
          />
        )}
      </MenuItem>
    )

  return (
    <>
      {create.length > 0 ? (
        <>
          <MenuGroup>
            <MenuGroupLabel>Create</MenuGroupLabel>
            {create}
          </MenuGroup>
          <MenuSeparator />
        </>
      ) : null}
      <MenuGroup>
        <MenuGroupLabel>Prompt</MenuGroupLabel>
        {recipe?.prompt ? (
          <MenuItem onClick={() => actions.onReusePrompt(item)}>
            <TypeIcon aria-hidden />
            Reuse prompt
          </MenuItem>
        ) : null}
        {recipe ? (
          <MenuItem onClick={() => actions.onReuseSettings(item)}>
            <SlidersHorizontalIcon aria-hidden />
            Reuse all settings
          </MenuItem>
        ) : null}
        {onImageToPrompt ? (
          <MenuItem onClick={() => onImageToPrompt(item)}>
            <ImageIcon aria-hidden />
            Image to Prompt
          </MenuItem>
        ) : null}
      </MenuGroup>
      <MenuSeparator />
      <MenuGroup>
        <MenuGroupLabel>File</MenuGroupLabel>
        <MenuItem
          onClick={() => {
            // The store shows its own failure.
            Promise.resolve(actions.onCopy(item.id)).catch(() => {})
          }}
        >
          <ClipboardIcon aria-hidden />
          Copy to clipboard
        </MenuItem>
        {onSaveAs ? (
          <MenuItem
            onClick={() => {
              // The store shows its own failure.
              Promise.resolve(onSaveAs(item.id)).catch(() => {})
            }}
          >
            <DownloadIcon aria-hidden />
            Save as…
          </MenuItem>
        ) : null}
        <MenuItem
          onClick={() => {
            // The store shows its own failure.
            Promise.resolve(actions.onReveal(item.id)).catch(() => {})
          }}
        >
          <FolderOpenIcon aria-hidden />
          Show in Explorer
        </MenuItem>
      </MenuGroup>
      <MenuSeparator />
      <MenuItem variant="destructive" onClick={() => actions.onDelete(item.id)}>
        <Trash2Icon aria-hidden />
        Delete
      </MenuItem>
    </>
  )
}

/** Where a right-click opened the menu, in viewport pixels. */
export type MenuPoint = { x: number; y: number }

/** A zero-size box at `point`, for anchoring the menu where the pointer was. */
function pointAnchor({ x, y }: MenuPoint) {
  return {
    getBoundingClientRect: () => ({
      x,
      y,
      width: 0,
      height: 0,
      top: y,
      left: x,
      right: x,
      bottom: y,
    }),
  }
}

/**
 * The one menu every gallery tile shares (the rail mounts it once): tiles open it
 * through `handle` with their ⋯ button, which passes the image id as the payload.
 * With `point` (a right-click), it opens at the pointer instead of under the button.
 */
export function GalleryItemMenu({
  handle,
  items,
  point,
  onClosed,
  actions,
}: {
  handle: MenuPrimitive.Handle<string>
  items: readonly GalleryItem[]
  point: MenuPoint | null
  /** Called once the menu has closed (after its exit animation). */
  onClosed: () => void
  actions: GalleryMenuActions
}) {
  return (
    <Menu
      handle={handle}
      onOpenChangeComplete={(open) => {
        if (!open) onClosed()
      }}
    >
      {({ payload }) => {
        const item = items.find((x) => x.id === payload)
        if (!item) return null
        return (
          <MenuPopup
            aria-label="Image actions"
            align={point ? "start" : "end"}
            anchor={point ? pointAnchor(point) : undefined}
          >
            <GalleryItemMenuItems item={item} actions={actions} />
          </MenuPopup>
        )
      }}
    </Menu>
  )
}
