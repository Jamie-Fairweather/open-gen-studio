"use client"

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

/** Props for {@link DiscardChangesDialog}. */
export type DiscardChangesDialogProps = {
  open: boolean
  /** Leave and throw the unsaved edits away. Runs before `onClose`. */
  onDiscard: () => void
  /** The dialog closed, by Discard or by Keep editing: drop the pending leave. */
  onClose: () => void
}

/** "Discard changes?" confirm shown before leaving a form with unsaved edits. */
export function DiscardChangesDialog({
  open,
  onDiscard,
  onClose,
}: DiscardChangesDialogProps) {
  return (
    <AlertDialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose()
      }}
    >
      <AlertDialogPopup>
        <AlertDialogHeader>
          <AlertDialogTitle>Discard changes?</AlertDialogTitle>
          <AlertDialogDescription>
            You have changes that are not saved yet. If you leave now, they are
            lost.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogClose render={<Button variant="outline" />}>
            Keep editing
          </AlertDialogClose>
          <AlertDialogClose
            render={<Button variant="destructive" />}
            onClick={onDiscard}
          >
            Discard
          </AlertDialogClose>
        </AlertDialogFooter>
      </AlertDialogPopup>
    </AlertDialog>
  )
}
