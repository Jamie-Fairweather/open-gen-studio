"use client"

import { getCurrentWindow } from "@tauri-apps/api/window"
import { useEffect, useRef, useState } from "react"
import { BrandMark } from "@/components/brand/brand-mark"
import { Titlebar } from "@/components/shell/titlebar"
import { useStudioStore } from "@/components/studio/store"
import { useMediaQuery } from "@/hooks/use-media-query"
import { isTauri } from "@/lib/host"
import { needsOnboarding } from "@/lib/first-run"
import { cn } from "@/lib/utils"

const MIN_MS = 500
/**
 * Safety only — normally dismisses when session/catalog hydrate finishes. It never cuts
 * the splash short while setup may still be needed (see `canForceDismissStartupOverlay`).
 */
const SAFETY_MS = 20_000
const EXIT_MS = 350

type Phase = "enter" | "run" | "exit" | "gone"

/** Keep covering until hydrate is done — and until onboarding owns the screen if needed. */
export function canDismissStartupOverlay(opts: {
  startupHydrated: boolean
  blueprintsLoaded: boolean
  onboardingCoverReady: boolean
  /** The saved first-run flag; `null` until startup has read it. */
  firstRunComplete: boolean | null
  needsOnboarding: boolean
  tauri: boolean
}): boolean {
  if (!opts.startupHydrated) return false
  if (!opts.tauri) return true
  // Catalog still loading — the wizard's Blueprint step needs it.
  if (!opts.blueprintsLoaded) return false
  if (opts.needsOnboarding) return opts.onboardingCoverReady
  // Flag not read yet — we don't know whether onboarding is required.
  if (opts.firstRunComplete === null) return false
  return true
}

/**
 * The safety timer may lift the splash before hydrate finishes only when that can't show
 * an un-set-up studio: outside the desktop app, or once the saved flag says first-run is
 * done. While setup is needed or not known yet, the splash waits for the setup cover.
 */
export function canForceDismissStartupOverlay(opts: {
  /** The saved first-run flag; `null` until startup has read it. */
  firstRunComplete: boolean | null
  needsOnboarding: boolean
  tauri: boolean
}): boolean {
  if (!opts.tauri) return true
  return opts.firstRunComplete !== null && !opts.needsOnboarding
}

/**
 * Splash cover until session/catalog hydrate — and until onboarding is opaque if first-run
 * is required. It carries its own titlebar so the window can be moved or closed while it
 * covers the studio (a slow start can keep it up for a while).
 */
export function StartupOverlay() {
  const [phase, setPhase] = useState<Phase>("enter")
  const reducedMotion = useMediaQuery("(prefers-reduced-motion: reduce)")
  const startupHydrated = useStudioStore((s) => s.startupHydrated)
  const blueprintsLoaded = useStudioStore((s) => s.blueprintsLoaded)
  const onboardingCoverReady = useStudioStore((s) => s.onboardingCoverReady)
  const firstRunComplete = useStudioStore((s) => s.firstRunComplete)
  const dismissRef = useRef<(() => void) | null>(null)
  const [safetyElapsed, setSafetyElapsed] = useState(false)

  const tauri = isTauri()
  const mustOnboard = tauri && needsOnboarding(firstRunComplete)
  const canDismiss =
    canDismissStartupOverlay({
      startupHydrated,
      blueprintsLoaded,
      onboardingCoverReady,
      firstRunComplete,
      needsOnboarding: mustOnboard,
      tauri,
    }) ||
    (safetyElapsed &&
      canForceDismissStartupOverlay({
        firstRunComplete,
        needsOnboarding: mustOnboard,
        tauri,
      }))

  useEffect(() => {
    // Belt-and-suspenders with Rust setup show() — fresh Store installs start hidden.
    if (isTauri()) {
      void getCurrentWindow()
        .show()
        .catch(() => {})
    }

    const skipExit = window.matchMedia(
      "(prefers-reduced-motion: reduce)"
    ).matches
    const startedAt = performance.now()
    let dismissed = false
    let exitAt = 0
    let goneAt = 0

    const start = requestAnimationFrame(() => {
      setPhase("run")
    })

    const dismiss = () => {
      if (dismissed) return
      dismissed = true
      const elapsed = performance.now() - startedAt
      const wait = Math.max(0, MIN_MS - elapsed)
      exitAt = window.setTimeout(() => setPhase("exit"), wait)
      goneAt = window.setTimeout(
        () => setPhase("gone"),
        wait + (skipExit ? 0 : EXIT_MS)
      )
    }
    dismissRef.current = dismiss

    const safetyAt = window.setTimeout(() => setSafetyElapsed(true), SAFETY_MS)

    return () => {
      dismissRef.current = null
      cancelAnimationFrame(start)
      window.clearTimeout(safetyAt)
      window.clearTimeout(exitAt)
      window.clearTimeout(goneAt)
    }
  }, [])

  useEffect(() => {
    if (canDismiss) dismissRef.current?.()
  }, [canDismiss])

  if (phase === "gone") return null

  return (
    <div
      className={cn(
        "fixed inset-0 z-(--z-startup) flex flex-col bg-background",
        !reducedMotion && "transition-opacity duration-300 ease-out",
        phase === "exit" && "opacity-0"
      )}
      aria-busy="true"
      aria-live="polite"
      aria-label="Open Gen Studio is starting"
    >
      <Titlebar
        leading={
          <div className="flex items-center gap-2 text-sm font-medium">
            <BrandMark className="size-4" />
            <span className="hidden sm:inline">Open Gen Studio</span>
          </div>
        }
      />
      <div className="relative flex min-h-0 flex-1 flex-col items-center justify-center">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_60%_45%_at_50%_48%,#141416_0%,transparent_70%)]"
        />

        <div
          className={cn(
            "relative flex flex-col items-center",
            !reducedMotion &&
              "transition-[opacity,transform] duration-500 ease-out",
            phase === "enter"
              ? "translate-y-1.5 opacity-0"
              : "translate-y-0 opacity-100"
          )}
        >
          <div className="mb-7 flex size-14 items-center justify-center rounded-2xl border border-primary/25 bg-primary/10 shadow-[0_0_40px_-12px] shadow-primary/40">
            <BrandMark className="size-7" />
          </div>

          <h1 className="font-heading text-3xl font-semibold tracking-tight text-foreground uppercase sm:text-4xl">
            Open Gen Studio
          </h1>

          <p className="mt-3 text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">
            Starting
          </p>
        </div>
      </div>
    </div>
  )
}
