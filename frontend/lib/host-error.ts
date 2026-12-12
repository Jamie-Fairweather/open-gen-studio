import {
  errorText,
  explainError,
  type ExplainedError,
} from "@/lib/explain-error"
import { collectDiagnostics, isTauri, openLogsDir } from "@/lib/host"
import {
  notify,
  notifyError,
  notifySuccess,
  type ToastAction,
} from "@/lib/notify"

/**
 * Host error toasts stay up longer than the 5 s default: they carry two sentences and the
 * Open logs / Copy diagnostics buttons. Hovering pauses the timer either way.
 */
export const HOST_ERROR_TIMEOUT_MS = 12_000

/** Open the app's log folder; a failure to open it is itself a (plain) error toast. */
export async function openLogs(): Promise<void> {
  try {
    await openLogsDir()
  } catch (e) {
    notifyError(errorText(e), "Could not open logs folder")
  }
}

/**
 * The text Copy diagnostics puts on the clipboard: what the user was shown, the technical
 * error, then the host report (build, GPU, ComfyUI state, log tails).
 */
export function diagnosticsText(
  error: ExplainedError | null,
  hostReport: string
): string {
  const lines: string[] = []
  if (error) {
    lines.push(
      `Error kind: ${error.kind}`,
      `Shown: ${error.title} - ${error.message}`,
      `Error text: ${error.detail || "(none)"}`,
      ""
    )
  }
  lines.push(hostReport.trim())
  return lines.join("\n")
}

async function hostReport(): Promise<string> {
  if (!isTauri()) return "(not running in the desktop app: no host report)"
  try {
    return await collectDiagnostics()
  } catch (e) {
    return `(could not collect the host report: ${errorText(e)})`
  }
}

/** Copy {@link diagnosticsText} for `error` (or just the host report) to the clipboard. */
export async function copyDiagnostics(
  error: ExplainedError | null = null
): Promise<void> {
  const text = diagnosticsText(error, await hostReport())
  try {
    await navigator.clipboard.writeText(text)
    notifySuccess(
      "Diagnostics copied",
      "Paste them into your bug report or message."
    )
  } catch (e) {
    notifyError(errorText(e), "Could not copy diagnostics")
  }
}

/** Open logs (desktop app only) and Copy diagnostics buttons for one explained error. */
export function errorActions(error: ExplainedError): ToastAction[] {
  const actions: ToastAction[] = []
  if (isTauri()) {
    actions.push({
      label: "Open logs",
      // openLogs shows its own failure.
      onClick: () => openLogs().catch(() => {}),
    })
  }
  actions.push({
    label: "Copy diagnostics",
    // copyDiagnostics shows its own failure.
    onClick: () => copyDiagnostics(error).catch(() => {}),
    // Stays up, so Open logs can be pressed after it.
    keepOpen: true,
  })
  return actions
}

/** Extra choices for {@link notifyHostError}. */
export type HostErrorToastOptions = {
  /** Turn an existing toast (a spinner, or an earlier toast for the same job) into this one. */
  id?: string
  /** What the app did about it, said between the message and the next step ("Still using Flux."). */
  note?: string
}

/**
 * Error toast for anything the host or ComfyUI reported: the error sorted into a known kind
 * (out of memory, missing model, ...), said in plain words with a next step, plus Open logs
 * and Copy diagnostics. The raw text only goes into the diagnostics. Use `notifyError` for
 * the app's own messages (form checks and the like) that need no logs.
 *
 * `title` is used when the error is not a known kind.
 */
export function notifyHostError(
  error: unknown,
  title = "Something went wrong",
  options: HostErrorToastOptions = {}
): ExplainedError {
  const explained = explainError(error, title)
  const note = options.note?.trim()
  notify({
    id: options.id,
    title: explained.title,
    description: [explained.message, note, explained.action]
      .filter(Boolean)
      .join(" "),
    type: "error",
    actions: errorActions(explained),
    timeout: HOST_ERROR_TIMEOUT_MS,
  })
  return explained
}
