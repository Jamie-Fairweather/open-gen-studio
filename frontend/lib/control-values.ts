import type { BlueprintControl } from "@/lib/host"

/** Whether a Blueprint control holds a number (seed, steps, CFG, size, …). */
export function isNumberControl(control: BlueprintControl): boolean {
  return control.type === "number" || control.type === "slider"
}

/** A finite number from a typed or stored value; NaN for empty text and non-numbers. */
function parseNumber(raw: unknown): number {
  if (typeof raw === "number") return raw
  if (typeof raw === "string" && raw.trim() !== "") return Number(raw.trim())
  return Number.NaN
}

/** Round (whole-number controls) and clamp `n` to the control's range from Rust. */
function fitRange(control: BlueprintControl, n: number): number {
  let next = control.integer ? Math.round(n) : n
  if (control.min != null) next = Math.max(control.min, next)
  if (control.max != null) next = Math.min(control.max, next)
  return next
}

/**
 * The control's default as an in-range number. A Blueprint without a usable
 * default falls back to the bottom of the range (or 0).
 */
export function controlDefaultNumber(control: BlueprintControl): number {
  const n = parseNumber(control.default)
  return fitRange(control, Number.isFinite(n) ? n : (control.min ?? 0))
}

/**
 * A number control's value made safe to store and send: empty text, junk or a
 * cleared field becomes the control's default, never 0; anything else is
 * rounded (whole-number controls) and clamped to the range Rust gave it, so
 * what a slider shows is what Generate sends.
 */
export function normalizeControlNumber(
  control: BlueprintControl,
  raw: unknown
): number {
  const n = parseNumber(raw)
  return Number.isFinite(n)
    ? fitRange(control, n)
    : controlDefaultNumber(control)
}

/**
 * `values` with every number control normalized (see `normalizeControlNumber`).
 * Text controls, unknown keys and unset numbers are left alone: an unset
 * number falls back to the Blueprint default in Rust.
 */
export function normalizeControlValues(
  controls: readonly BlueprintControl[],
  values: Record<string, unknown>
): Record<string, unknown> {
  const next = { ...values }
  for (const control of controls) {
    if (!isNumberControl(control) || next[control.id] === undefined) continue
    next[control.id] = normalizeControlNumber(control, next[control.id])
  }
  return next
}
