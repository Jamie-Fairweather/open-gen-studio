"use client"

import { getCurrentWindow } from "@tauri-apps/api/window"
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type PointerEvent,
  type ReactNode,
} from "react"
import { createPortal, flushSync } from "react-dom"
import { getDataDirMoveActive, subscribeDataDirMove } from "@/lib/data-dir-move"
import { isTauri, showSnapLayouts } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notifyError } from "@/lib/notify"
import { cn } from "@/lib/utils"

/** Shared across every Titlebar mount (studio + first-run overlay). */
let sharedFullscreen = false
/**
 * True while a fullscreen toggle is talking to the window. A second press (a fast double
 * F11) is dropped instead of starting a toggle that reads half-changed window state.
 */
let fullscreenToggling = false
/**
 * The window was maximized when fullscreen began, so leaving fullscreen maximizes it
 * again. Shared, because the titlebar that exits may not be the one that entered.
 */
let restoreMaximizeOnExit = false
const fullscreenListeners = new Set<() => void>()
const f11Callbacks = new Set<() => void>()

/** How long the pointer rests on maximize before Snap Layouts open, as Windows does. */
export const SNAP_LAYOUTS_HOVER_MS = 500

function subscribeFullscreen(onStoreChange: () => void) {
  fullscreenListeners.add(onStoreChange)
  return () => {
    fullscreenListeners.delete(onStoreChange)
  }
}

function getFullscreenSnapshot() {
  return sharedFullscreen
}

function setSharedFullscreen(next: boolean) {
  if (sharedFullscreen === next) return
  sharedFullscreen = next
  for (const listener of fullscreenListeners) listener()
}

/** Reset shared fullscreen state between tests. @internal vitest */
export function resetTitlebarFullscreenForTests() {
  setSharedFullscreen(false)
  fullscreenToggling = false
  restoreMaximizeOnExit = false
}

function onF11KeyDown(event: KeyboardEvent) {
  if (event.key !== "F11") return
  event.preventDefault()
  f11Callbacks.values().next().value?.()
}

function CaptionButton({
  label,
  onClick,
  className,
  children,
  ...pointer
}: {
  label: string
  onClick: () => void
  className?: string
  children: ReactNode
} & Pick<
  ComponentProps<"button">,
  "onPointerEnter" | "onPointerLeave" | "onPointerDown"
>) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      className={cn(
        "inline-flex h-full w-11 items-center justify-center text-muted-foreground transition-colors hover:bg-foreground/10 hover:text-foreground",
        className
      )}
      onClick={onClick}
      {...pointer}
    >
      {children}
    </button>
  )
}

function waitFrame() {
  return new Promise<void>((resolve) => {
    requestAnimationFrame(() => resolve())
  })
}

type TitlebarProps = {
  /** Left end of the bar (e.g. app title). */
  leading?: ReactNode
  /** Centered content (e.g. nav tabs). */
  children?: ReactNode
  /** Right side, just before window controls (optional utilities). */
  trailing?: ReactNode
}

/**
 * Full-width frameless title bar — same tone as the side rails (`bg-popover`).
 *
 * Fullscreen follows the known-good frameless Windows pattern (same as Paperling /
 * the workaround for tauri-apps/tauri#11788):
 * - track fullscreen ourselves (`isFullscreen()` is unreliable when undecorated)
 * - unmaximize before entering fullscreen (maximized + fullscreen leaves a taskbar gap)
 * - restore maximize on exit
 * - cover the unavoidable double-resize with an opaque transition dip
 * - ignore presses while a toggle is still under way
 *
 * Resting the pointer on maximize opens Windows 11 Snap Layouts, like a native button.
 */
export function Titlebar({ leading, children, trailing }: TitlebarProps) {
  const [maximized, setMaximized] = useState(false)
  const fullscreen = useSyncExternalStore(
    subscribeFullscreen,
    getFullscreenSnapshot,
    () => false
  )
  const [fsCover, setFsCover] = useState<"hidden" | "opaque" | "fading">(
    "hidden"
  )
  const coverTimersRef = useRef<number[]>([])
  const snapTimerRef = useRef<number | null>(null)

  useEffect(() => {
    // Store/SSR assume desktop during hydrate; skip until Tauri IPC exists.
    if (!isTauri()) return

    const win = getCurrentWindow()
    let unlisten: (() => void) | undefined

    // The maximize icon only follows the window; if it can't be read it keeps its last look.
    const syncMaximized = () => {
      win.isMaximized().then(setMaximized, () => {})
    }
    syncMaximized()
    win.onResized(syncMaximized).then(
      (fn) => {
        unlisten = fn
      },
      () => {}
    )

    return () => unlisten?.()
  }, [])

  // Cover and Snap Layouts timers must not fire after unmount.
  useEffect(
    () => () => {
      for (const id of coverTimersRef.current) window.clearTimeout(id)
      if (snapTimerRef.current !== null) {
        window.clearTimeout(snapTimerRef.current)
      }
    },
    []
  )

  async function toggleFullscreen() {
    if (fullscreenToggling) return
    fullscreenToggling = true
    const next = !getFullscreenSnapshot()
    // A fade left over from the last toggle must not hide this toggle's cover.
    for (const id of coverTimersRef.current) window.clearTimeout(id)
    coverTimersRef.current = []

    try {
      // Inside the try: if it throws, `finally` must still clear the guard.
      const win = getCurrentWindow()
      // Instant opaque cover so the unmaximize↔fullscreen reflow isn't visible.
      // flushSync + a frame wait ensures the cover paints before the OS resize.
      flushSync(() => setFsCover("opaque"))
      await waitFrame()

      if (next) {
        restoreMaximizeOnExit = await win.isMaximized()
        if (restoreMaximizeOnExit) {
          await win.unmaximize()
        }
        await win.setFullscreen(true)
      } else {
        await win.setFullscreen(false)
        if (restoreMaximizeOnExit) {
          restoreMaximizeOnExit = false
          await win.maximize()
          setMaximized(true)
        }
      }

      setSharedFullscreen(next)
    } catch (e) {
      notifyHostError(e, "Couldn't change full screen")
    } finally {
      fullscreenToggling = false
      // Let the OS settle, then fade the cover out.
      coverTimersRef.current.push(
        window.setTimeout(() => {
          setFsCover("fading")
          coverTimersRef.current.push(
            window.setTimeout(() => setFsCover("hidden"), 300)
          )
        }, 200)
      )
    }
  }

  function cancelSnapLayouts() {
    if (snapTimerRef.current === null) return
    window.clearTimeout(snapTimerRef.current)
    snapTimerRef.current = null
  }

  /** Rest the mouse on maximize to open Snap Layouts (Windows 11; a no-op elsewhere). */
  function scheduleSnapLayouts(event: PointerEvent<HTMLButtonElement>) {
    if (event.pointerType !== "mouse" || fullscreen || !isTauri()) return
    cancelSnapLayouts()
    snapTimerRef.current = window.setTimeout(() => {
      snapTimerRef.current = null
      // F11 during the wait: no flyout over a fullscreen window.
      if (getFullscreenSnapshot()) return
      // Nice to have: a failure only means no flyout, so it stays quiet.
      void showSnapLayouts().catch(() => {})
    }, SNAP_LAYOUTS_HOVER_MS)
  }

  const onToggleFullscreen = useEffectEvent(() => {
    // toggleFullscreen shows its own failure.
    toggleFullscreen().catch(() => {})
  })

  useEffect(() => {
    const cb = () => onToggleFullscreen()
    const wasEmpty = f11Callbacks.size === 0
    f11Callbacks.add(cb)
    if (wasEmpty) window.addEventListener("keydown", onF11KeyDown)
    return () => {
      f11Callbacks.delete(cb)
      if (f11Callbacks.size === 0) {
        window.removeEventListener("keydown", onF11KeyDown)
      }
    }
  }, [])

  const win = () => getCurrentWindow()
  const dataDirMoving = useSyncExternalStore(
    subscribeDataDirMove,
    getDataDirMoveActive,
    () => false
  )

  function requestClose() {
    if (dataDirMoving || getDataDirMoveActive()) {
      notifyError(
        "Wait for the data folder move to finish before closing.",
        "Can't close yet"
      )
      return
    }
    win()
      .close()
      .catch((e: unknown) => notifyHostError(e, "Couldn't close the window"))
  }

  return (
    <div className="relative z-50 grid h-(--titlebar-height) shrink-0 grid-cols-[1fr_auto_1fr] items-stretch border-b border-border bg-popover">
      {fsCover !== "hidden" && typeof document !== "undefined"
        ? createPortal(
            <div
              className={cn(
                "pointer-events-none fixed inset-0 z-(--z-fullscreen-cover) bg-background",
                fsCover === "fading" &&
                  "opacity-0 transition-opacity duration-300 ease-out"
              )}
              aria-hidden
            />,
            document.body
          )
        : null}
      <div className="flex min-w-0">
        {leading ? (
          <div className="flex shrink-0 items-center pr-2 pl-3">{leading}</div>
        ) : null}
        <div
          // Explicit false while fullscreen — required for Tauri + app-region CSS.
          data-tauri-drag-region={!fullscreen}
          className="min-w-0 flex-1"
        />
      </div>

      <div className="flex min-w-0 items-center px-1">{children}</div>

      <div className="flex min-w-0">
        <div data-tauri-drag-region={!fullscreen} className="min-w-0 flex-1" />
        {trailing ? (
          <div className="flex shrink-0 items-center pr-1">{trailing}</div>
        ) : null}
        <div className="flex shrink-0">
          <CaptionButton
            label={fullscreen ? "Exit fullscreen" : "Fullscreen"}
            onClick={() => {
              // toggleFullscreen shows its own failure.
              toggleFullscreen().catch(() => {})
            }}
          >
            {fullscreen ? (
              <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
                <path
                  d="M1 3h2V1M7 1v2h2M9 7H7v2M3 9V7H1"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.2"
                />
              </svg>
            ) : (
              <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
                <path
                  d="M1 3V1h2M7 1h2v2M9 7v2H7M3 9H1V7"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.2"
                />
              </svg>
            )}
          </CaptionButton>
          <CaptionButton
            label="Minimize"
            onClick={() => {
              win()
                .minimize()
                .catch((e: unknown) =>
                  notifyHostError(e, "Couldn't minimize the window")
                )
            }}
          >
            <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
              <path d="M1 5h8" stroke="currentColor" strokeWidth="1.2" />
            </svg>
          </CaptionButton>
          <CaptionButton
            label={
              fullscreen
                ? "Exit fullscreen"
                : maximized
                  ? "Restore"
                  : "Maximize"
            }
            onPointerEnter={scheduleSnapLayouts}
            onPointerLeave={cancelSnapLayouts}
            onPointerDown={cancelSnapLayouts}
            onClick={() => {
              cancelSnapLayouts()
              if (fullscreen) {
                toggleFullscreen().catch(() => {})
                return
              }
              win()
                .toggleMaximize()
                .catch((e: unknown) =>
                  notifyHostError(e, "Couldn't resize the window")
                )
            }}
          >
            {fullscreen || maximized ? (
              <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
                <path
                  d="M2.5 3.5h5v5h-5zm1.5-1.5h5v5"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.2"
                />
              </svg>
            ) : (
              <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
                <rect
                  x="1.5"
                  y="1.5"
                  width="7"
                  height="7"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.2"
                />
              </svg>
            )}
          </CaptionButton>
          <CaptionButton
            label="Close"
            className="hover:bg-[#e81123] hover:text-white"
            onClick={requestClose}
          >
            <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden>
              <path
                d="M1.5 1.5l7 7M8.5 1.5l-7 7"
                stroke="currentColor"
                strokeWidth="1.2"
              />
            </svg>
          </CaptionButton>
        </div>
      </div>
    </div>
  )
}
