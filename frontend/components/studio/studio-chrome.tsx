"use client"

import { SettingsIcon } from "lucide-react"
import Link from "next/link"
import { useRouter } from "next/navigation"
import { useState, useSyncExternalStore, type ReactNode } from "react"
import { BrandMark } from "@/components/brand/brand-mark"
import { JobQueueRail } from "@/components/jobs/job-queue-rail"
import { ModeToggle } from "@/components/studio/mode-toggle"
import { RuntimeStartBanner } from "@/components/studio/runtime-start-banner"
import { StudioDialogs } from "@/components/studio/studio-dialogs"
import { useStudioStore } from "@/components/studio/store"
import { SETTINGS_TAB, titlebarTabs } from "@/components/studio/studio-tabs"
import { DiscardChangesDialog, Titlebar } from "@/components/shell"
import { Button } from "@/components/ui/button"
import { WithTooltip } from "@/components/ui/tooltip"
import { CHAT_PATH, modeOfTab, type AppMode } from "@/lib/app-mode"
import { chatEnabled } from "@/lib/chat/flag"
import { hasUnfinishedDownloads } from "@/lib/download-snapshot"
import { cn } from "@/lib/utils"

const subscribeNoop = () => () => {}

/**
 * Desktop shell: titlebar tabs, job-queue rail, and store-wired dialogs. Browser visitors
 * get a desktop-only notice. While a page has unsaved edits, the tabs (and the mode
 * toggle) ask before leaving. While Chat is on (`chatEnabled`), a Chat | Studio toggle
 * sits after the app name: Studio shows the nav as it always was, Chat a Chat item
 * and the icons both modes share. With Chat off there is no toggle and the nav is
 * Studio's.
 */
export function StudioChrome({ children }: { children: ReactNode }) {
  const desktop = useStudioStore((s) => s.desktop)
  const studioTab = useStudioStore((s) => s.studioTab)
  const appMode = useStudioStore((s) => s.appMode)
  const lastStudioPath = useStudioStore((s) => s.lastStudioPath)
  // Off while prerendering (no localStorage there), so the static page hydrates cleanly.
  const chatOn = useSyncExternalStore(subscribeNoop, chatEnabled, () => false)
  // Only the yes/no the dot shows: the snapshot itself changes every progress tick.
  const downloading = useStudioStore((s) =>
    hasUnfinishedDownloads(s.downloadSnapshot)
  )
  const unsavedEdits = useStudioStore((s) => s.unsavedEdits)
  const setUnsavedEdits = useStudioStore((s) => s.setUnsavedEdits)
  const router = useRouter()
  const [pendingHref, setPendingHref] = useState<string | null>(null)

  // Chat off: no toggle, and the nav is Studio's whatever the store says.
  const mode: AppMode = chatOn ? appMode : "studio"
  const { pages, utility } = titlebarTabs(mode)

  /** Hold a tab switch until the user agrees to drop unsaved edits. */
  function guardNavigate(href: string) {
    return (e: { preventDefault: () => void }) => {
      // The current tab's own link doesn't leave the page.
      if (!unsavedEdits || href === `/${studioTab}`) return
      e.preventDefault()
      setPendingHref(href)
    }
  }

  /**
   * The toggle's switch: Chat opens the Chat page (it keeps the thread that was open),
   * Studio the last Studio page used. Clicking the mode already selected does the same
   * from a page both modes share (Downloads, Settings), and nothing on that mode's own
   * pages. Unsaved edits ask first, like a tab.
   */
  function switchMode(next: AppMode) {
    if (modeOfTab(studioTab) === next) return
    const href = next === "chat" ? CHAT_PATH : lastStudioPath
    let held = false
    guardNavigate(href)({ preventDefault: () => (held = true) })
    if (!held) router.push(href)
  }

  if (!desktop) {
    return (
      <div className="mx-auto flex min-h-dvh max-w-lg flex-col justify-center gap-3 p-8">
        <h1 className="font-heading text-2xl font-semibold tracking-tight">
          Open Gen Studio
        </h1>
        <p className="text-sm text-muted-foreground">
          Local store and host APIs run inside the Tauri desktop shell. Start
          with <code className="font-mono text-xs">bun run desktop</code>.
        </p>
      </div>
    )
  }

  return (
    <div className="relative flex h-dvh flex-col overflow-hidden bg-background">
      <Titlebar
        leading={
          <div className="flex items-center gap-2 text-sm font-medium">
            <BrandMark className="size-4" />
            <span className="hidden sm:inline">Open Gen Studio</span>
            {chatOn ? <ModeToggle mode={mode} onSwitch={switchMode} /> : null}
          </div>
        }
      >
        <nav className="flex min-w-0 [scrollbar-width:none] items-center gap-0.5 overflow-x-auto text-sm [-ms-overflow-style:none] [&::-webkit-scrollbar]:hidden">
          {pages.map((tab) => {
            const active = studioTab === tab.id
            return (
              <Link
                key={tab.id}
                href={`/${tab.id}`}
                onNavigate={guardNavigate(`/${tab.id}`)}
                aria-current={active ? "page" : undefined}
                className={cn(
                  "relative shrink-0 px-2 py-1 transition-colors sm:px-2.5",
                  active
                    ? "font-medium text-foreground"
                    : "text-muted-foreground hover:text-foreground"
                )}
              >
                {tab.label}
                {active ? (
                  <span
                    aria-hidden
                    className="absolute inset-x-2 -bottom-0.5 h-0.5 rounded-full bg-primary sm:inset-x-2.5"
                  />
                ) : null}
              </Link>
            )
          })}
          {pages.length > 0 ? (
            <span aria-hidden className="mx-1 h-4 w-px shrink-0 bg-border" />
          ) : null}
          <div className="flex shrink-0 items-center gap-0.5">
            {utility.map((tab) => {
              const active = studioTab === tab.id
              const showDot = tab.id === "downloads" && downloading
              const Icon = tab.icon
              // The button's aria-label is its whole name, so the dot's meaning goes in it.
              const label = showDot
                ? `${tab.label} (download in progress)`
                : tab.label
              return (
                <WithTooltip key={tab.id} label={tab.label}>
                  <Button
                    size="icon-sm"
                    variant="ghost"
                    className={cn("relative shrink-0", active && "bg-accent")}
                    aria-label={label}
                    aria-current={active ? "page" : undefined}
                    render={
                      <Link
                        href={`/${tab.id}`}
                        onNavigate={guardNavigate(`/${tab.id}`)}
                      />
                    }
                  >
                    <Icon />
                    {showDot ? (
                      <span
                        aria-hidden
                        className="absolute -top-0.5 -right-0.5 size-1.5 rounded-full bg-primary"
                      />
                    ) : null}
                  </Button>
                </WithTooltip>
              )
            })}
            <WithTooltip label={SETTINGS_TAB.label}>
              <Button
                size="icon-sm"
                variant="ghost"
                className={cn(
                  "relative shrink-0",
                  studioTab === SETTINGS_TAB.id && "bg-accent"
                )}
                aria-label={SETTINGS_TAB.label}
                aria-current={
                  studioTab === SETTINGS_TAB.id ? "page" : undefined
                }
                render={
                  <Link
                    href="/settings"
                    onNavigate={guardNavigate("/settings")}
                  />
                }
              >
                <SettingsIcon />
              </Button>
            </WithTooltip>
          </div>
        </nav>
      </Titlebar>

      <RuntimeStartBanner />

      <div className="relative min-h-0 flex-1 overflow-hidden">{children}</div>

      <JobQueueRail />

      <StudioDialogs />

      <DiscardChangesDialog
        open={pendingHref != null}
        onDiscard={() => {
          if (!pendingHref) return
          setUnsavedEdits(false)
          router.push(pendingHref)
        }}
        onClose={() => setPendingHref(null)}
      />
    </div>
  )
}
