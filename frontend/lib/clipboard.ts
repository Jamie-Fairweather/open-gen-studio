import { notifyError, notifySuccess } from "@/lib/notify"

/**
 * What to say when the clipboard refuses. The browser's own reason ("Document is not
 * focused.", a missing `navigator.clipboard`) means nothing to people, and it is almost
 * always the window losing focus.
 */
export const COPY_REFUSED_MESSAGE =
  "The clipboard didn't take it. Click in the app window, then try again."

/**
 * Copy `text`, then toast "Copied" only once the clipboard took it, or say it refused.
 * `navigator.clipboard` is missing outside a secure context; that is a failure too, never
 * a silent "Copied".
 */
export function copyText(text: string): Promise<void> {
  return Promise.resolve()
    .then(() => navigator.clipboard.writeText(text))
    .then(
      () => notifySuccess("Copied"),
      () => notifyError(COPY_REFUSED_MESSAGE, "Could not copy")
    )
}
