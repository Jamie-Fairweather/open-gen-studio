/** The overlay's colour: DESIGN.md's acid lime (`#d4ff00`), as RGB. */
export const CHANGE_LIME = [212, 255, 0] as const

/** Opacity of the faint fill inside the changed area, 0 to 255 (about 22%). */
export const CHANGE_FILL_ALPHA = 56

/**
 * Long edge, in pixels, the change mask is scaled to before it is traced. The overlay is
 * stretched over the picture, so this keeps the outline a few screen pixels wide whatever
 * the picture's size, and the tracing quick.
 */
export const CHANGE_TRACE_PX = 512

/** Width of the outline, in pixels of the traced mask. */
export const CHANGE_OUTLINE_PX = 2

/** `width`×`height` scaled so the long edge is at most `max`, never below 1×1. */
export function traceSize(
  width: number,
  height: number,
  max: number = CHANGE_TRACE_PX
): { width: number; height: number } {
  const scale = Math.min(1, max / Math.max(width, height, 1))
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  }
}

/**
 * Turn `rgba` (a grey change mask read from a canvas, `width`×`height`, white where the
 * picture changed) into the "Show what changed" overlay, in place: a lime outline
 * `outline` pixels wide along the inside edge of each changed area, a faint lime fill
 * inside it, and clear everywhere else. The picture's own border is not an edge, so an
 * area that runs off the picture isn't framed.
 */
export function paintChangeOverlay(
  rgba: Uint8ClampedArray,
  width: number,
  height: number,
  outline: number = CHANGE_OUTLINE_PX
): void {
  const inside = new Uint8Array(width * height)
  for (let i = 0; i < inside.length; i++) {
    inside[i] = rgba[i * 4] >= 128 && rgba[i * 4 + 3] >= 128 ? 1 : 0
  }
  const [r, g, b] = CHANGE_LIME
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = y * width + x
      const o = i * 4
      if (!inside[i]) {
        rgba[o] = 0
        rgba[o + 1] = 0
        rgba[o + 2] = 0
        rgba[o + 3] = 0
        continue
      }
      let edge = false
      for (let dy = -outline; dy <= outline && !edge; dy++) {
        const ny = y + dy
        if (ny < 0 || ny >= height) continue
        for (let dx = -outline; dx <= outline; dx++) {
          const nx = x + dx
          if (nx < 0 || nx >= width) continue
          if (!inside[ny * width + nx]) {
            edge = true
            break
          }
        }
      }
      rgba[o] = r
      rgba[o + 1] = g
      rgba[o + 2] = b
      rgba[o + 3] = edge ? 255 : CHANGE_FILL_ALPHA
    }
  }
}
