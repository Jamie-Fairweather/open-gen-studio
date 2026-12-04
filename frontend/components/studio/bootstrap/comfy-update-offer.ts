import { comfyuiUpdateCheck, type ComfyUpdateCheck } from "@/lib/host"
import { notify } from "@/lib/notify"

/** Toast id for the ComfyUI update offer, so checking again replaces it instead of stacking. */
export const COMFY_UPDATE_TOAST_ID = "comfy-update"

/** The version half of a pin marker (`v0.28.0|nvidia` → `v0.28.0`). */
function pinVersion(pin: string | null): string | null {
  const version = pin?.split("|")[0]?.trim()
  return version || null
}

/**
 * Ask before updating ComfyUI when this release pins a build the working install isn't. The
 * app never starts that 2 GB download by itself: the current ComfyUI keeps running, and jobs
 * restored at startup run on it, until the user says yes. `onUpdate` starts the install.
 * Resolves true when an update is waiting (and the user was told).
 */
export async function offerComfyUpdate(
  onUpdate: () => void,
  check: () => Promise<ComfyUpdateCheck> = comfyuiUpdateCheck
): Promise<boolean> {
  let status: ComfyUpdateCheck
  try {
    status = await check()
  } catch {
    return false
  }
  if (!status.updateReady) return false

  const want = pinVersion(status.expected)
  const have = pinVersion(status.installed)
  const what =
    want && have && want !== have
      ? `This version of the app uses ComfyUI ${want} (you have ${have}).`
      : `This version of the app needs a fresh copy of ComfyUI${want ? ` ${want}` : ""} for your GPU.`
  const later = "You can also do it later with Reinstall in Settings."

  if (status.spaceProblem) {
    notify({
      id: COMFY_UPDATE_TOAST_ID,
      title: "Not enough space to update ComfyUI",
      description: `${what} ${status.spaceProblem} ${later}`,
      type: "warning",
      timeout: 0,
    })
    return true
  }
  notify({
    id: COMFY_UPDATE_TOAST_ID,
    title: "ComfyUI update ready",
    description: `${what} The update downloads about 2 GB. Your current ComfyUI keeps working until the new one is ready. ${later}`,
    type: "info",
    timeout: 0,
    action: { label: "Update now", onClick: onUpdate },
  })
  return true
}
