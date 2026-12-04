import { notifyError, notifySuccess } from "@/lib/notify"

/**
 * Copy `text`, then toast "Copied" only once the clipboard took it, or say why it
 * refused. `navigator.clipboard` is missing outside a secure context; that is a
 * failure too, never a silent "Copied".
 */
export function copyText(text: string): Promise<void> {
  return Promise.resolve()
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
