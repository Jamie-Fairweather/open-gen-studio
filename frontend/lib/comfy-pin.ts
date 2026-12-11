import type { PinStatus, RuntimeInstall } from "@/lib/host"

/** The version half of a ComfyUI pin marker (`v0.48.0|nvidia` → `v0.48.0`). */
export function pinVersion(pin: string | null | undefined): string | null {
  const version = pin?.split("|")[0]?.trim()
  return version || null
}

/** Badge colour for {@link comfyStatus}. */
export type ComfyStatusTone = "success" | "warning" | "error" | "info"

/** What Settings says about ComfyUI right now, in plain words. */
export type ComfyStatusView = { label: string; tone: ComfyStatusTone }

/**
 * Plain status for the ComfyUI row in Settings: whether it is installed, installing,
 * running or stopped. `healthy` is the app's own check that it answers; a process that
 * runs but doesn't answer is "Not responding".
 */
export function comfyStatus(
  comfy: RuntimeInstall | null | undefined,
  healthy: boolean
): ComfyStatusView {
  if (!comfy) return { label: "Not installed", tone: "warning" }
  if (comfy.installState === "installing") {
    return { label: "Installing…", tone: "info" }
  }
  if (comfy.installState === "failed") {
    return { label: "Install failed", tone: "error" }
  }
  if (comfy.status === "starting") return { label: "Starting…", tone: "info" }
  if (comfy.status === "running") {
    return healthy
      ? { label: "Running", tone: "success" }
      : { label: "Not responding", tone: "warning" }
  }
  return comfy.lastStartError
    ? { label: "Stopped after an error", tone: "error" }
    : { label: "Stopped", tone: "info" }
}

/**
 * What Reinstall would change, or null when ComfyUI already matches what this version of
 * the app wants. A new version names it; the same version means another GPU build.
 */
export function comfyUpdateNote(
  pin: PinStatus | null | undefined
): string | null {
  if (!pin || pin.matches || !pin.installed) return null
  const want = pinVersion(pin.expected)
  const have = pinVersion(pin.installed)
  if (want && have && want !== have) {
    return `Version ${want} is ready. Reinstall to get it.`
  }
  return "Reinstall to switch to the build for your GPU (see GPU above)."
}

/** One app-managed ComfyUI extension's state, for Settings. */
export function extensionState(pin: PinStatus): string {
  if (pin.matches) return "Ready"
  if (!pin.installed) return "Not installed"
  return "Updates when next used"
}
