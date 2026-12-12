"use client"

import { SearchIcon, StarIcon, XIcon } from "lucide-react"
import { useEffect, useState } from "react"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Tabs, TabsList, TabsTab } from "@/components/ui/tabs"
import {
  forgetPrompt,
  listPrompts,
  savePrompt,
  unsavePrompt,
  type PromptEntry,
  type PromptList,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { cn } from "@/lib/utils"

/** How long typing in the search waits before it asks the host again. */
const SEARCH_DELAY_MS = 150

type PromptLibraryProps = {
  /** The prompt in the bar, offered to Save. */
  prompt: string
  /** The negative prompt the bar would send; empty when the Blueprint has none. */
  negativePrompt: string
  /** Put a library prompt in the bar. */
  onUse: (entry: PromptEntry) => void
}

/**
 * The prompt library: recent prompts (Generate adds them) and saved ones, with search. It
 * loads when mounted, so mount it only while its popover is open.
 */
export function PromptLibrary({
  prompt,
  negativePrompt,
  onUse,
}: PromptLibraryProps) {
  const [list, setList] = useState<PromptList>("recent")
  const [query, setQuery] = useState("")
  // Bumped after a change, to read the list again.
  const [reload, setReload] = useState(0)
  const [loaded, setLoaded] = useState<{
    key: string
    list: PromptList
    entries: PromptEntry[]
  } | null>(null)
  const [savedKey, setSavedKey] = useState<string | null>(null)
  const search = query.trim()
  const key = `${list}\n${search}\n${reload}`
  const loading = loaded?.key !== key
  // While a search or a change reloads, the last rows of this list stay up instead of
  // flashing empty; another list's rows never show under this tab.
  const entries = loaded?.list === list ? loaded.entries : []

  const current = prompt.trim()
  const currentNegative = negativePrompt.trim()
  const currentKey = `${current}\n${currentNegative}`
  const currentSaved =
    savedKey === currentKey ||
    entries.some(
      (e) =>
        e.savedAt != null &&
        e.prompt === current &&
        e.negative === currentNegative
    )

  useEffect(() => {
    let cancelled = false
    const timer = window.setTimeout(
      () => {
        listPrompts(list, search)
          .then((next) => {
            if (!cancelled) setLoaded({ key, list, entries: next })
          })
          .catch((e) => {
            if (cancelled) return
            notifyHostError(e, "Couldn't load your prompts")
            setLoaded({ key, list, entries: [] })
          })
      },
      search ? SEARCH_DELAY_MS : 0
    )
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [key, list, search])

  async function saveCurrent() {
    try {
      await savePrompt(current, currentNegative)
      setSavedKey(currentKey)
      setReload((n) => n + 1)
    } catch (e) {
      notifyHostError(e, "Couldn't save the prompt")
    }
  }

  async function toggleSaved(entry: PromptEntry) {
    try {
      if (entry.savedAt != null) {
        await unsavePrompt(entry.id)
        if (savedKey === `${entry.prompt}\n${entry.negative}`) setSavedKey(null)
      } else {
        await savePrompt(entry.prompt, entry.negative)
      }
      setReload((n) => n + 1)
    } catch (e) {
      notifyHostError(e, "Couldn't change the saved prompts")
    }
  }

  async function forget(entry: PromptEntry) {
    try {
      await forgetPrompt(entry.id)
      setReload((n) => n + 1)
    } catch (e) {
      notifyHostError(e, "Couldn't remove the prompt")
    }
  }

  const empty = loading
    ? "Loading prompts…"
    : search
      ? "No prompts match your search."
      : list === "recent"
        ? "Prompts you generate with show up here."
        : "Nothing saved yet. Star a prompt to keep it here."

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center justify-between gap-2">
        <Tabs value={list} onValueChange={(v) => setList(v as PromptList)}>
          <TabsList variant="underline" className="gap-1">
            <TabsTab value="recent" className="h-8 px-2.5 text-sm">
              Recent
            </TabsTab>
            <TabsTab value="saved" className="h-8 px-2.5 text-sm">
              Saved
            </TabsTab>
          </TabsList>
        </Tabs>
        <Button
          type="button"
          size="xs"
          variant="outline"
          disabled={!current || currentSaved}
          onClick={() => {
            // saveCurrent shows its own failure.
            saveCurrent().catch(() => {})
          }}
        >
          <StarIcon className={cn(currentSaved && "fill-current")} />
          {currentSaved ? "Saved" : "Save prompt"}
        </Button>
      </div>

      <div className="relative">
        <SearchIcon
          className="pointer-events-none absolute top-1/2 left-2.5 z-10 size-3.5 -translate-y-1/2 text-muted-foreground"
          aria-hidden
        />
        <Input
          type="search"
          size="sm"
          aria-label="Search prompts"
          placeholder="Search prompts"
          className="*:data-[slot=input]:ps-7.5"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      </div>

      <div aria-busy={loading} className="-mx-1">
        {entries.length === 0 ? (
          <p
            role="status"
            className="px-2 py-6 text-center text-xs text-muted-foreground"
          >
            {empty}
          </p>
        ) : (
          <ul
            aria-label={list === "recent" ? "Recent prompts" : "Saved prompts"}
            className="flex max-h-72 flex-col gap-0.5 overflow-y-auto"
          >
            {entries.map((entry) => {
              const saved = entry.savedAt != null
              return (
                <li
                  key={entry.id}
                  className="flex items-start gap-0.5 rounded-lg pe-1 transition-colors hover:bg-muted/50"
                >
                  <button
                    type="button"
                    onClick={() => onUse(entry)}
                    className="min-w-0 flex-1 rounded-lg px-2 py-1.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    <span className="line-clamp-2 text-sm text-foreground">
                      {entry.prompt}
                    </span>
                    {entry.negative ? (
                      <span className="mt-0.5 line-clamp-1 text-2xs text-muted-foreground">
                        Avoid: {entry.negative}
                      </span>
                    ) : null}
                  </button>
                  <Button
                    type="button"
                    size="icon-xs"
                    variant="ghost"
                    className="mt-1 shrink-0"
                    aria-label="Star prompt"
                    aria-pressed={saved}
                    onClick={() => {
                      // toggleSaved shows its own failure.
                      toggleSaved(entry).catch(() => {})
                    }}
                  >
                    <StarIcon
                      className={cn(saved && "fill-current text-primary")}
                    />
                  </Button>
                  {list === "recent" ? (
                    <Button
                      type="button"
                      size="icon-xs"
                      variant="ghost"
                      className="mt-1 shrink-0 text-muted-foreground"
                      aria-label="Remove from recent"
                      onClick={() => {
                        // forget shows its own failure.
                        forget(entry).catch(() => {})
                      }}
                    >
                      <XIcon />
                    </Button>
                  ) : null}
                </li>
              )
            })}
          </ul>
        )}
      </div>
    </div>
  )
}
