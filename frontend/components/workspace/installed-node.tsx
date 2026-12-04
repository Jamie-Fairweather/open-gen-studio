"use client"

import { Trash2Icon } from "lucide-react"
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

/** A custom node a panel installed on first use, offered for Uninstall. */
export type InstalledNodeProps = {
  /** What it is called, e.g. "ControlNet preprocessors". */
  name: string
  /** What the confirm says Uninstall does, and what brings it back. */
  description: string
  /** Remove it. Shows its own outcome and failure (a queued job using it refuses). */
  onUninstall: () => Promise<void>
  disabled?: boolean
}

/**
 * One line saying a custom node is installed, with an Uninstall that asks first. Panels
 * show it only while the node is on disk.
 */
export function InstalledNode({
  name,
  description,
  onUninstall,
  disabled = false,
}: InstalledNodeProps) {
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [uninstalling, setUninstalling] = useState(false)

  const uninstall = async () => {
    setUninstalling(true)
    try {
      await onUninstall()
    } finally {
      setUninstalling(false)
    }
  }

  return (
    <div className="flex items-center justify-between gap-2">
      <p className="min-w-0 text-3xs text-muted-foreground">
        <span className="text-foreground">{name}</span> installed
      </p>
      <Button
        type="button"
        size="xs"
        variant="ghost"
        className="shrink-0"
        disabled={disabled || uninstalling}
        aria-label={`Uninstall ${name}`}
        onClick={() => setConfirmOpen(true)}
      >
        <Trash2Icon className="size-3" />
        {uninstalling ? "Uninstalling…" : "Uninstall"}
      </Button>
      <AlertDialog open={confirmOpen} onOpenChange={setConfirmOpen}>
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>Uninstall {name}?</AlertDialogTitle>
            <AlertDialogDescription>{description}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                // onUninstall shows the outcome, and any failure, itself.
                uninstall().catch(() => {})
              }}
            >
              Uninstall
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </div>
  )
}
