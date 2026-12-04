/** Human size for catalog / download rows (1024-based). */
export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(1)} KB`
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`
  return `${(n / 1024 ** 3).toFixed(2)} GB`
}

/**
 * Elapsed/remaining as `45s` / `3m 12s` / `1h 5m`; invalid → `-`. Rounds to whole seconds
 * before splitting, so 119.5 s reads `2m`, never `1m 60s`.
 */
export function formatDuration(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) return "-"
  const total = Math.max(1, Math.ceil(secs))
  if (total < 60) return `${total}s`
  const m = Math.floor(total / 60)
  const s = total % 60
  if (m < 60) return s > 0 ? `${m}m ${s}s` : `${m}m`
  const h = Math.floor(m / 60)
  const rm = m % 60
  return rm > 0 ? `${h}h ${rm}m` : `${h}h`
}

/**
 * Coarser buckets so download ETAs don't flicker every tick. Rounds to whole minutes before
 * splitting off hours, so it never reads `~1h 60m` or `~0h 55m`.
 */
export function formatEta(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) return "-"
  const bucket = Math.max(5, Math.ceil(secs / 5) * 5)
  if (bucket < 60) return `~${bucket}s`
  const mins = Math.max(1, Math.round(secs / 60))
  if (mins < 60) return `~${mins}m`
  const h = Math.floor(mins / 60)
  const m = mins % 60
  return m > 0 ? `~${h}h ${m}m` : `~${h}h`
}
