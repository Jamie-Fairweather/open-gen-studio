"use client"

import {
  BrushIcon,
  ClipboardIcon,
  DownloadIcon,
  EllipsisIcon,
  ShuffleIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
} from "lucide-react"
import { useState } from "react"
import {
  computeActiveSelectedId,
  computeTabBlueprints,
} from "@/components/studio/slices/tab-compute"
import { selectChatContinueFrom } from "@/components/studio/slices/chat"
import { useStudioStore } from "@/components/studio/store"
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import {
  Menu,
  MenuCheckboxItem,
  MenuItem,
  MenuPopup,
  MenuSeparator,
  MenuTrigger,
} from "@/components/ui/menu"
import { WithTooltip } from "@/components/ui/tooltip"
import type {
  Blueprint,
  ChatAssetView,
  ChatMessage,
  GalleryItem,
} from "@/lib/host"
import { inpaintSupported } from "@/lib/inpaint"
import { RetryButton } from "./message-actions"

/** The Gallery picture the copy, save and Image-mode actions work on; null for none. */
function galleryPicture(asset: ChatAssetView): GalleryItem | null {
  const item = asset.deleted ? null : asset.galleryItem
  return item?.category === "image" ? item : null
}

/**
 * True when the Image tab's Blueprint (the user's pick there, whichever page asks: Chat
 * has its own tab) can inpaint, so Inpaint in Image mode has somewhere to go.
 */
export function imageTabCanInpaint(
  blueprints: Blueprint[],
  selectedId: string | null
): boolean {
  const tab = computeTabBlueprints(blueprints, "image")
  const activeId = computeActiveSelectedId(tab, selectedId)
  return inpaintSupported(tab.find((bp) => bp.id === activeId)?.arch)
}

/** The Show what changed toggle a picture's menu offers. */
export type ChangeToggle = {
  /** The outline is on the picture. */
  shown: boolean
  /** Turn the outline on or off. */
  onShownChange: (shown: boolean) => void
}

/** Props for {@link PictureActions}. */
export type PictureActionsProps = {
  /** The message that lists the picture. */
  message: ChatMessage
  /** The picture. */
  asset: ChatAssetView
  /** Offer Retry for the reply here (under its last picture). */
  retry: boolean
  /** Show what changed, for an Edit that kept the untouched areas; null otherwise. */
  change: ChangeToggle | null
}

/**
 * One row of small icon buttons under a reply's picture: copy to clipboard, save, Retry,
 * and a ⋯ menu with the rest: Open in Image mode (its Blueprint and settings), Vary, and
 * Inpaint in Image mode (when the Image tab's Blueprint can), through the same store
 * actions as the Gallery; Continue from here; Show what changed; and Delete picture (asks
 * first). A deleted picture keeps only Retry.
 */
export function PictureActions({
  message,
  asset,
  retry,
  change,
}: PictureActionsProps) {
  const blueprints = useStudioStore((s) => s.blueprints)
  const selectedId = useStudioStore((s) => s.selectedId)
  const copy = useStudioStore((s) => s.handleCopyGalleryImage)
  const saveAs = useStudioStore((s) => s.handleSaveGalleryItemAs)
  const reuse = useStudioStore((s) => s.handleReuseGallerySettings)
  const vary = useStudioStore((s) => s.handleVaryGalleryImage)
  const inpaint = useStudioStore((s) => s.handleInpaintGalleryImage)
  const picked = useStudioStore((s) => {
    const from = selectChatContinueFrom(s)
    return from?.messageId === message.id && from.idx === asset.idx
  })
  const continueChatFrom = useStudioStore((s) => s.continueChatFrom)
  const deleteChatPicture = useStudioStore((s) => s.deleteChatPicture)
  const [confirming, setConfirming] = useState(false)
  const item = galleryPicture(asset)
  const shown = !asset.deleted
  if (!shown && !retry) return null

  return (
    <div
      role="group"
      aria-label="Picture actions"
      className="flex items-center gap-0.5 text-muted-foreground"
    >
      {item ? (
        <>
          <WithTooltip label="Copy to clipboard">
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              aria-label="Copy to clipboard"
              onClick={() => {
                // The store shows its own failure.
                copy(item.id).catch(() => {})
              }}
            >
              <ClipboardIcon />
            </Button>
          </WithTooltip>
          <WithTooltip label="Save as…">
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              aria-label="Save as…"
              onClick={() => {
                // The store shows its own failure.
                saveAs(item.id).catch(() => {})
              }}
            >
              <DownloadIcon />
            </Button>
          </WithTooltip>
        </>
      ) : null}
      {retry ? <RetryButton messageId={message.id} size="icon-sm" /> : null}
      {shown ? (
        <Menu>
          <WithTooltip label="More">
            <MenuTrigger
              render={
                <Button
                  type="button"
                  size="icon-sm"
                  variant="ghost"
                  aria-label="More actions"
                />
              }
            >
              <EllipsisIcon />
            </MenuTrigger>
          </WithTooltip>
          <MenuPopup align="start">
            {item ? (
              <>
                <MenuItem onClick={() => reuse(item)}>
                  <SlidersHorizontalIcon />
                  Open in Image mode
                </MenuItem>
                <MenuItem onClick={() => vary(item)}>
                  <ShuffleIcon />
                  Vary
                </MenuItem>
                {imageTabCanInpaint(blueprints, selectedId) ? (
                  <MenuItem onClick={() => inpaint(item)}>
                    <BrushIcon />
                    Inpaint in Image mode
                  </MenuItem>
                ) : null}
                <MenuSeparator />
              </>
            ) : null}
            <MenuCheckboxItem
              checked={picked}
              closeOnClick
              onCheckedChange={(on) =>
                continueChatFrom(
                  on ? { messageId: message.id, idx: asset.idx } : null
                )
              }
            >
              Continue from here
            </MenuCheckboxItem>
            {change ? (
              <MenuCheckboxItem
                checked={change.shown}
                closeOnClick
                onCheckedChange={change.onShownChange}
              >
                Show what changed
              </MenuCheckboxItem>
            ) : null}
            {item ? (
              <>
                <MenuSeparator />
                <MenuItem
                  variant="destructive"
                  onClick={() => setConfirming(true)}
                >
                  <Trash2Icon />
                  Delete picture
                </MenuItem>
              </>
            ) : null}
          </MenuPopup>
        </Menu>
      ) : null}

      <AlertDialog open={confirming} onOpenChange={setConfirming}>
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete this picture?</AlertDialogTitle>
            <AlertDialogDescription>
              It goes to the Recycle Bin and leaves the Gallery too. The chat
              keeps a note that it was here.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                // deleteChatPicture shows its own failure.
                if (item) deleteChatPicture(item.id).catch(() => {})
              }}
            >
              Delete
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </div>
  )
}
