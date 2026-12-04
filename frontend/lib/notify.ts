import { toastManager } from "@/components/ui/toast"

type ToastType = "success" | "error" | "info" | "warning" | "loading"

/** Toast id for "Starting runtime…": a failed start turns this same toast into the error. */
export const RUNTIME_TOAST_ID = "runtime"

/** App toast via the shared toast manager; `action` adds one button that runs `onClick`. */
export function notify(input: {
  id?: string
  title: string
  description?: string
  type?: ToastType
  action?: { label: string; onClick: () => void }
}) {
  const action = input.action
  toastManager.add({
    id: input.id,
    title: input.title,
    description: input.description,
    type: input.type,
    ...(action
      ? { actionProps: { children: action.label, onClick: action.onClick } }
      : {}),
  })
}

/**
 * Error toast. Each call is its own toast with its own timeout, so two failures both show;
 * pass `id` only to turn an existing toast (e.g. a spinner) into this error.
 */
export function notifyError(
  message: string,
  title = "Something went wrong",
  id?: string
) {
  notify({ id, title, description: message, type: "error" })
}

/** Success toast. Each call is its own toast unless `id` names one to replace. */
export function notifySuccess(
  title: string,
  description?: string,
  id?: string
) {
  notify({ id, title, description, type: "success" })
}

/** Info toast; optional id for later dismiss / replace. */
export function notifyInfo(title: string, description?: string, id?: string) {
  notify({ id, title, description, type: "info" })
}

/** Loading toast that flips to success when `done` is set. */
export function notifyProgress(
  id: string,
  title: string,
  description?: string,
  done?: boolean
) {
  notify({
    id,
    title,
    description,
    type: done ? "success" : "loading",
  })
}

/** Change a toast only if it is still showing; never opens a new one (quiet flows stay quiet). */
export function notifyUpdate(
  id: string,
  input: { title: string; description?: string; type?: ToastType }
) {
  toastManager.update(id, input)
}

/** Close a toast by id (progress / info). */
export function notifyDismiss(id: string) {
  toastManager.close(id)
}
