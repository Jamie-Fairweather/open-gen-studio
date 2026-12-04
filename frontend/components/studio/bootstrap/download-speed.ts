import type { DownloadProgress } from "@/lib/host"

export const SPEED_WINDOW_MS = 20_000
export const SPEED_MIN_MS = 5_000
/** No new bytes for this long: the speed starts falling towards zero. */
export const SPEED_IDLE_MS = 2_000
/** No new bytes for this long: the transfer reads as stalled, with no speed or ETA. */
export const STALL_MS = 10_000

type SpeedSample = { t: number; bytes: number; url: string }

/**
 * The `downloads://progress` fields the tracker reads. Anything but `downloading` ends the
 * transfer; `total` is null until the remote reports a size.
 */
export type DownloadProgressPayload = Pick<
  DownloadProgress,
  "status" | "downloaded" | "total" | "url"
>

/**
 * Tracks download throughput with a sliding window + EMA for stable ETA display.
 *
 * Progress events only come while bytes arrive, so a stalled transfer sends nothing. Call
 * `tick()` on a timer: once no bytes have come for `SPEED_IDLE_MS` the speed decays, and
 * after `STALL_MS` it drops to 0 and `onStalledChange(true)` fires, so the screens show
 * "stalled" rather than the last speed and an ETA that never moves.
 */
export function createDownloadSpeedTracker(
  onSpeedChange: (bps: number) => void,
  onStalledChange: (stalled: boolean) => void = () => {}
) {
  let speedSamples: SpeedSample[] = []
  let emaSpeed = 0
  let publishedSpeed = 0
  /** A transfer is under way (a `downloading` event came and nothing has ended it). */
  let transferring = false
  let lastBytes = -1
  let lastUrl = ""
  let lastBytesAt = 0
  let stalled = false

  const setStalled = (next: boolean) => {
    if (stalled === next) return
    stalled = next
    onStalledChange(next)
  }

  const publish = (bps: number) => {
    publishedSpeed = bps
    onSpeedChange(bps)
  }

  return {
    getEmaSpeed: () => emaSpeed,
    isStalled: () => stalled,
    update(p: DownloadProgressPayload) {
      const now = performance.now()
      const trackedBytes = p.downloaded
      // Any ended transfer stops the clock, not just a finished one.
      if (p.status !== "downloading") {
        speedSamples = []
        emaSpeed = 0
        transferring = false
        lastBytes = -1
        publish(0)
        setStalled(false)
        return
      }
      if (!transferring || trackedBytes > lastBytes || p.url !== lastUrl) {
        lastBytesAt = now
        lastBytes = trackedBytes
        lastUrl = p.url
        if (stalled) {
          // Bytes again: measure afresh rather than averaging across the stall.
          speedSamples = []
          setStalled(false)
        }
      }
      transferring = true
      if (p.total == null || p.total <= trackedBytes) return

      // Keep EMA across files so overall ETA doesn't collapse between steps.
      if (speedSamples.length > 0 && speedSamples[0]!.url !== p.url) {
        speedSamples = []
      }
      speedSamples.push({ t: now, bytes: trackedBytes, url: p.url })
      const cutoff = now - SPEED_WINDOW_MS
      while (speedSamples.length > 1 && speedSamples[0]!.t < cutoff) {
        speedSamples.shift()
      }
      while (
        speedSamples.length > 1 &&
        speedSamples[speedSamples.length - 1]!.bytes < speedSamples[0]!.bytes
      ) {
        speedSamples.shift()
      }
      if (speedSamples.length >= 2) {
        const oldest = speedSamples[0]!
        const newest = speedSamples[speedSamples.length - 1]!
        const dtMs = newest.t - oldest.t
        if (dtMs >= SPEED_MIN_MS) {
          const windowSpeed = ((newest.bytes - oldest.bytes) / dtMs) * 1000
          emaSpeed =
            emaSpeed > 0 ? emaSpeed * 0.95 + windowSpeed * 0.05 : windowSpeed
          // Only publish meaningful changes - cuts UI thrash from tiny speed noise.
          const delta = Math.abs(emaSpeed - publishedSpeed)
          if (
            publishedSpeed === 0 ||
            delta / publishedSpeed > 0.06 ||
            delta > 256 * 1024
          ) {
            publish(emaSpeed)
          }
        }
      }
    },
    /** Call about once a second: lets the speed fall, then go stalled, while no bytes arrive. */
    tick() {
      if (!transferring || stalled) return
      const now = performance.now()
      const idle = now - lastBytesAt
      if (idle >= STALL_MS) {
        speedSamples = []
        emaSpeed = 0
        publish(0)
        setStalled(true)
        return
      }
      if (idle < SPEED_IDLE_MS || emaSpeed <= 0) return
      // The window's bytes spread over the time up to now, not up to the last event.
      const oldest = speedSamples[0]
      const newest = speedSamples[speedSamples.length - 1]
      if (!oldest || !newest || now <= oldest.t) return
      const decayed = ((newest.bytes - oldest.bytes) / (now - oldest.t)) * 1000
      if (decayed < emaSpeed) {
        emaSpeed = decayed
        publish(emaSpeed)
      }
    },
  }
}
