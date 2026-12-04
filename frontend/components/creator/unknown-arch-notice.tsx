"use client"

import { TriangleAlertIcon } from "lucide-react"
import { useId, useState } from "react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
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
  Select,
  SelectItem,
  SelectPopup,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { ARCH_ITEMS, type ArchKey } from "@/lib/creator-arches"
import { convertArchWarning, unknownArchMessage } from "./recipe-form-helpers"

/** Props for {@link UnknownArchNotice}. */
export type UnknownArchNoticeProps = {
  /** The arch saved in the pack's manifest (empty when it has none). */
  arch: string
  name: string
  id: string
  /** Off while the pack loads or saves. */
  disabled?: boolean
  /** Open the pack as the picked family; runs once the warning is confirmed. */
  onConvert: (key: ArchKey) => void
}

/**
 * Shown in place of the form for a Blueprint whose arch this build doesn't know: there
 * are no model slots or defaults to show for it, and saving would change its family.
 * The one way out is deliberate: pick a family, read what converting does, confirm.
 */
export function UnknownArchNotice({
  arch,
  name,
  id,
  disabled = false,
  onConvert,
}: UnknownArchNoticeProps) {
  const labelId = useId()
  const [picked, setPicked] = useState<(typeof ARCH_ITEMS)[number] | null>(null)
  const [confirmOpen, setConfirmOpen] = useState(false)
  return (
    <Alert variant="warning">
      <TriangleAlertIcon />
      <AlertTitle>Unknown model family</AlertTitle>
      <AlertDescription className="space-y-2">
        <p>
          <span className="font-medium text-foreground">{name || id}</span>{" "}
          <span className="font-mono text-xs">({id})</span>
        </p>
        <p>{unknownArchMessage(arch)}</p>
        <div className="flex flex-wrap items-end gap-2 pt-1">
          <div className="flex min-w-48 flex-1 flex-col gap-1">
            <span
              id={labelId}
              className="text-2xs font-medium text-muted-foreground"
            >
              Convert to
            </span>
            <Select
              items={ARCH_ITEMS}
              value={picked}
              onValueChange={setPicked}
              disabled={disabled}
            >
              <SelectTrigger className="w-full" aria-labelledby={labelId}>
                <SelectValue placeholder="Pick a model family" />
              </SelectTrigger>
              <SelectPopup alignItemWithTrigger={false}>
                {ARCH_ITEMS.map((item) => (
                  <SelectItem key={item.value} value={item}>
                    {item.label}
                  </SelectItem>
                ))}
              </SelectPopup>
            </Select>
          </div>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={disabled || picked == null}
            onClick={() => setConfirmOpen(true)}
          >
            Convert…
          </Button>
        </div>
      </AlertDescription>

      <AlertDialog open={confirmOpen} onOpenChange={setConfirmOpen}>
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Convert {name || id} to {picked?.label}?
            </AlertDialogTitle>
            <AlertDialogDescription>
              {picked ? convertArchWarning(arch, picked.label) : null}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => {
                if (picked) onConvert(picked.value)
              }}
            >
              Convert
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </Alert>
  )
}
