"use client"

import { CopyIcon } from "lucide-react"
import { Button } from "@/components/ui/button"
import { notifyError, notifySuccess } from "@/lib/notify"

/** Copy `text`; "Copied" only once the clipboard took it, an error toast when it refused. */
function copyToClipboard(text: string) {
  // navigator.clipboard is missing outside a secure context; that is a failure too.
  Promise.resolve()
    .then(() => navigator.clipboard.writeText(text))
    .then(
      () => notifySuccess("Copied"),
      (e: unknown) =>
        notifyError(
          e instanceof Error ? e.message : String(e),
          "Could not copy"
        )
    )
}

/** Copy and Use-in-Studio actions for tool output. */
export function ToolResultActions({
  copyText,
  copyDisabled,
  useInStudioDisabled,
  onUseInStudio,
}: {
  copyText: string
  copyDisabled: boolean
  useInStudioDisabled: boolean
  onUseInStudio: () => void
}) {
  return (
    <>
      <Button
        type="button"
        size="sm"
        variant="ghost"
        className="min-h-9 gap-1.5"
        disabled={copyDisabled}
        onClick={() => copyToClipboard(copyText)}
      >
        <CopyIcon className="size-3.5" />
        Copy
      </Button>
      <Button
        type="button"
        size="sm"
        className="min-h-9"
        disabled={useInStudioDisabled}
        onClick={onUseInStudio}
      >
        Use in Studio
      </Button>
    </>
  )
}
