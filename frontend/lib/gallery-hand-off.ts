/**
 * Image actions whose result lands in the studio (the prompt bar, the start image, the
 * mask editor, the Advanced rail), so a full-screen gallery over the studio steps aside
 * after them. The rest (delete, favourite, copy, save, upscale, remove background,
 * Show in Explorer) leave the user where they are. The gallery menu and the image
 * viewer name these actions alike.
 */
export const STUDIO_HAND_OFF_ACTIONS = [
  "onVary",
  "onEdit",
  "onInpaint",
  "onUseAsControl",
  "onReusePrompt",
  "onReuseSettings",
  "onImageToPrompt",
  "onInstallEditBlueprint",
] as const

/**
 * `actions` with each studio hand-off (see `STUDIO_HAND_OFF_ACTIONS`) followed by
 * `close`. Missing actions stay missing, and every other entry is passed through as is.
 */
export function closeAfterHandOff<T extends object>(
  actions: T,
  close: () => void
): T {
  const out = { ...actions } as Record<string, unknown>
  for (const key of STUDIO_HAND_OFF_ACTIONS) {
    const action = out[key]
    if (typeof action !== "function") continue
    out[key] = (...args: unknown[]) => {
      const result: unknown = action(...args)
      close()
      return result
    }
  }
  return out as T
}
