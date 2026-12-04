"use client"

import { useState } from "react"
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

/** Props for {@link ChangeArchDialog}. */
export type ChangeArchDialogProps = {
  /** Label of the arch waiting to be applied; `null` keeps the dialog closed. */
  nextArchLabel: string | null
  /** Switch arch and replace the model URLs. Runs before `onClose`. */
  onConfirm: () => void
  /** The dialog closed, by either button: drop the pending switch. */
  onClose: () => void
}

/** "Change architecture?" confirm shown before an arch switch replaces entered model URLs. */
export function ChangeArchDialog({
  nextArchLabel,
  onConfirm,
  onClose,
}: ChangeArchDialogProps) {
  // Keep naming the arch while the dialog animates closed after the switch is dropped.
  const [label, setLabel] = useState(nextArchLabel)
  if (nextArchLabel != null && nextArchLabel !== label) setLabel(nextArchLabel)
  return (
    <AlertDialog
      open={nextArchLabel != null}
      onOpenChange={(next) => {
        if (!next) onClose()
      }}
    >
      <AlertDialogPopup>
        <AlertDialogHeader>
          <AlertDialogTitle>Change architecture to {label}?</AlertDialogTitle>
          <AlertDialogDescription>
            The model URLs you entered are replaced with {label}&apos;s
            defaults, and the sampler, steps and CFG reset to its settings.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogClose render={<Button variant="outline" />}>
            Keep current
          </AlertDialogClose>
          <AlertDialogClose
            render={<Button variant="destructive" />}
            onClick={onConfirm}
          >
            Change and clear URLs
          </AlertDialogClose>
        </AlertDialogFooter>
      </AlertDialogPopup>
    </AlertDialog>
  )
}
