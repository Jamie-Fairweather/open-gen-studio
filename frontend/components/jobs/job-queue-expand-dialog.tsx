"use client"

import {
  DndContext,
  KeyboardSensor,
  PointerSensor,
  closestCenter,
  useSensor,
  useSensors,
} from "@dnd-kit/core"
import {
  SortableContext,
  sortableKeyboardCoordinates,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable"
import { useEffect, useEffectEvent, useRef, useState } from "react"
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogDescription,
  DialogHeader,
  DialogPopup,
  DialogTitle,
} from "@/components/ui/dialog"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Spinner } from "@/components/ui/spinner"
import { Tabs, TabsList, TabsTab } from "@/components/ui/tabs"
import { ClearQueueDialog } from "@/components/jobs/clear-queue-dialog"
import { HistoryDetail, HistoryRow } from "@/components/jobs/history-ui"
import { queueBlockedByPause } from "@/components/jobs/queue-labels"
import { SortableActiveRow } from "@/components/jobs/sortable-active-row"
import {
  runningStepLabel,
  useJobQueueActions,
} from "@/components/jobs/use-job-queue-actions"
import { useStudioStore } from "@/components/studio/store"
import { createListenerScope } from "@/lib/host/listener-scope"
import {
  clearJobHistory,
  deleteJobHistoryItem,
  HISTORY_PAGE_SIZE,
  listJobHistory,
  onJobHistory,
  type JobHistoryItem,
  type JobHistoryPage,
  type PageCursor,
} from "@/lib/host"
import { explainError } from "@/lib/explain-error"
import { notifyHostError } from "@/lib/host-error"
import { notifySuccess } from "@/lib/notify"
import { isDeletePending, scheduleUndoableDelete } from "@/lib/undo-delete"
import { cn } from "@/lib/utils"

function historyDeleteKey(jobId: string) {
  return `history:${jobId}`
}

/** "image" or "3 images". */
function imagesNoun(count: number) {
  return count === 1 ? "image" : `${count} images`
}

function isPurgeable(row: JobHistoryItem) {
  return row.status === "cancelled" || row.status === "failed"
}

/** Most rows the host returns per call (`PAGE_MAX` in Rust). */
const HOST_PAGE_MAX = 500

/**
 * The newest `want` finished jobs, as one page: a refresh reloads as many rows as
 * the user has scrolled through, so the list doesn't shrink under them.
 */
async function fetchHistoryTop(want: number): Promise<JobHistoryPage> {
  let page = await listJobHistory(null, Math.min(want, HOST_PAGE_MAX))
  const items = [...page.items]
  while (page.next && items.length < want) {
    page = await listJobHistory(
      page.next,
      Math.min(want - items.length, HOST_PAGE_MAX)
    )
    items.push(...page.items)
  }
  return { ...page, items }
}

/** Put a row back in the newest-first order the host lists history in. */
function insertByUpdatedAt(
  history: JobHistoryItem[],
  row: JobHistoryItem
): JobHistoryItem[] {
  const at = history.findIndex((h) => h.updatedAt < row.updatedAt)
  return at < 0
    ? [...history, row]
    : [...history.slice(0, at), row, ...history.slice(at)]
}

/** Why History could not load, with a Retry; rows already shown stay below it. */
function HistoryLoadError({
  message,
  onRetry,
  className,
}: {
  message: string
  onRetry: () => void
  className?: string
}) {
  return (
    <div
      role="alert"
      className={cn(
        "flex flex-col items-center gap-2 text-center text-sm",
        className
      )}
    >
      <p className="text-destructive">Couldn&apos;t load job history.</p>
      <p className="text-xs text-muted-foreground">{message}</p>
      <Button type="button" size="sm" variant="outline" onClick={onRetry}>
        Retry
      </Button>
    </div>
  )
}

/** Full-size queue: sortable active lane plus finished-job history. */
export function JobQueueExpandDialog() {
  const open = useStudioStore((s) => s.queueExpandOpen)
  const setOpen = useStudioStore((s) => s.setQueueExpandOpen)
  const {
    jobQueue,
    waitingIds,
    clearQueue,
    requestClear,
    clearConfirmOpen,
    setClearConfirmOpen,
    reorderWaiting,
    dragAccessibility,
  } = useJobQueueActions()
  const genStep = useStudioStore((s) => s.genStep)
  const [history, setHistory] = useState<JobHistoryItem[]>([])
  const [historyNext, setHistoryNext] = useState<PageCursor | null>(null)
  // Across every page (the host counts them), minus rows hidden for Undo.
  const [historyCounts, setHistoryCounts] = useState({
    total: 0,
    purgeable: 0,
  })
  const [loadingOlder, setLoadingOlder] = useState(false)
  // "loading" until the first list arrives, so an empty History never flashes "No
  // finished jobs yet" before it has looked; "error" keeps why the last load failed.
  const [historyLoad, setHistoryLoad] = useState<
    | { state: "loading" }
    | { state: "ready" }
    | { state: "error"; message: string }
  >({ state: "loading" })
  // Bumped by each refresh, so a slower earlier load can't overwrite a newer list.
  const historyGeneration = useRef(0)
  const [tab, setTab] = useState<"active" | "history">("active")
  const [tabSyncedOpen, setTabSyncedOpen] = useState(open)
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [confirmDelete, setConfirmDelete] = useState<{
    id: string
    clearAll?: boolean
    imageCount?: number
  } | null>(null)
  const historyRefreshTimer = useRef<ReturnType<typeof setTimeout> | null>(null)

  // Empty bar opens via the history icon — land on History. Otherwise Active.
  if (open !== tabSyncedOpen) {
    setTabSyncedOpen(open)
    if (open) {
      setTab(jobQueue.length === 0 ? "history" : "active")
    }
  }

  const loadHistory = () => {
    const generation = ++historyGeneration.current
    void fetchHistoryTop(Math.max(HISTORY_PAGE_SIZE, history.length))
      .then((page) => {
        if (generation !== historyGeneration.current) return
        // Rows waiting out their Undo window stay hidden across refreshes.
        const hidden = page.items.filter((i) =>
          isDeletePending(historyDeleteKey(i.jobId))
        )
        const items = page.items.filter((i) => !hidden.includes(i))
        setHistory(items)
        setHistoryNext(page.next)
        setHistoryCounts({
          total: page.total - hidden.length,
          purgeable: page.purgeable - hidden.filter(isPurgeable).length,
        })
        setSelectedId((prev) => {
          if (prev && items.some((i) => i.jobId === prev)) return prev
          return items[0]?.jobId ?? null
        })
        setHistoryLoad({ state: "ready" })
      })
      .catch((e: unknown) => {
        if (generation !== historyGeneration.current) return
        // Keep any rows already shown: they are still true, just not refreshed.
        setHistoryLoad({
          state: "error",
          message: explainError(e, "Couldn't load job history").message,
        })
      })
  }
  const refreshHistory = useEffectEvent(loadHistory)
  const retryHistory = () => {
    setHistoryLoad({ state: "loading" })
    loadHistory()
  }

  const loadOlderHistory = () => {
    if (!historyNext || loadingOlder) return
    const generation = historyGeneration.current
    setLoadingOlder(true)
    void listJobHistory(historyNext)
      .then((page) => {
        if (generation !== historyGeneration.current) return
        setHistory((prev) => {
          const known = new Set(prev.map((h) => h.jobId))
          const older = page.items.filter(
            (i) =>
              !known.has(i.jobId) && !isDeletePending(historyDeleteKey(i.jobId))
          )
          return [...prev, ...older]
        })
        setHistoryNext(page.next)
      })
      .catch((e: unknown) => notifyHostError(e, "Couldn't load older jobs"))
      .finally(() => setLoadingOlder(false))
  }

  const scheduleHistoryRefresh = useEffectEvent(() => {
    if (historyRefreshTimer.current) clearTimeout(historyRefreshTimer.current)
    historyRefreshTimer.current = setTimeout(() => {
      historyRefreshTimer.current = null
      refreshHistory()
    }, 120)
  })

  useEffect(() => {
    if (!open) return
    refreshHistory()
    const listeners = createListenerScope()
    listeners.add(onJobHistory(() => scheduleHistoryRefresh()))
    return () => {
      listeners.dispose()
      if (historyRefreshTimer.current) {
        clearTimeout(historyRefreshTimer.current)
        historyRefreshTimer.current = null
      }
    }
  }, [open])

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    })
  )

  const runningStep = runningStepLabel(jobQueue, genStep)
  const blocked = queueBlockedByPause(jobQueue)

  const selected = history.find((h) => h.jobId === selectedId) ?? null
  const purgeableCount = historyCounts.purgeable
  const confirmImages = confirmDelete?.imageCount ?? 0
  const confirmThem = confirmImages === 1 ? "it" : "them"

  // Same flow as the gallery: hide now, Undo toast, then the real delete.
  const removeHistory = (id: string, deleteImages: boolean) => {
    const index = history.findIndex((h) => h.jobId === id)
    if (index < 0) return
    const row = history[index]!
    const next = history.filter((h) => h.jobId !== id)
    const purgeable = isPurgeable(row) ? 1 : 0
    setHistory(next)
    setHistoryCounts((c) => ({
      total: c.total - 1,
      purgeable: c.purgeable - purgeable,
    }))
    if (selectedId === id) {
      setSelectedId((next[index] ?? next[index - 1])?.jobId ?? null)
    }
    const images = row.galleryItems.length
    let counted = false
    scheduleUndoableDelete({
      key: historyDeleteKey(id),
      title: deleteImages
        ? `Job and ${imagesNoun(images)} deleted`
        : "Removed from history",
      description:
        !deleteImages && images > 0
          ? `Kept the ${imagesNoun(images)} in the gallery`
          : undefined,
      commit: () => deleteJobHistoryItem(id, deleteImages),
      restore: () => {
        setHistory((prev) =>
          prev.some((h) => h.jobId === id) ? prev : insertByUpdatedAt(prev, row)
        )
        // Refreshes kept it hidden and out of the counts until now; count it back once.
        if (counted) return
        counted = true
        setHistoryCounts((c) => ({
          total: c.total + 1,
          purgeable: c.purgeable + purgeable,
        }))
      },
    })
  }

  // Bulk purge has no Undo, so it always confirms first.
  const purgeHistory = () => {
    clearJobHistory(true)
      .then(() => {
        setHistoryCounts((c) => ({
          total: c.total - c.purgeable,
          purgeable: 0,
        }))
        setHistory((prev) => {
          const next = prev.filter((h) => !isPurgeable(h))
          setSelectedId((sel) => {
            if (sel && next.some((h) => h.jobId === sel)) return sel
            return next[0]?.jobId ?? null
          })
          return next
        })
        notifySuccess("Purged cancelled & failed")
      })
      .catch((e: unknown) =>
        notifyHostError(e, "Couldn't clear cancelled and failed jobs")
      )
  }

  // Rows with images ask whether to keep them; Shift+click keeps them, no prompt.
  const deleteHistory = (id: string, shiftKey: boolean) => {
    const row = history.find((h) => h.jobId === id)
    const imageCount = row?.galleryItems.length ?? 0
    if (imageCount > 0 && !shiftKey) {
      setConfirmDelete({ id, imageCount })
      return
    }
    removeHistory(id, false)
  }

  return (
    <>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogPopup
          className="h-[min(88dvh,820px)] w-[min(92vw,960px)] max-w-[960px] sm:max-w-[960px]"
          showCloseButton
        >
          <DialogHeader className="gap-3 px-5 pt-5 pb-0 sm:px-5">
            <DialogTitle className="sr-only">Job queue</DialogTitle>
            <DialogDescription className="sr-only">
              Running and waiting jobs, and finished job history.
            </DialogDescription>
            <Tabs
              value={tab}
              onValueChange={(v) => setTab(v as "active" | "history")}
              className="gap-0"
            >
              <div className="flex items-center justify-between gap-3 pe-10">
                <TabsList variant="underline" className="gap-1">
                  <TabsTab
                    value="active"
                    className="h-8 items-center gap-1.5 px-2.5 text-sm"
                  >
                    <span>Active</span>
                    {jobQueue.length > 0 ? (
                      <span className="text-sm leading-none text-muted-foreground tabular-nums">
                        {jobQueue.length}
                      </span>
                    ) : null}
                  </TabsTab>
                  <TabsTab
                    value="history"
                    className="h-8 items-center gap-1.5 px-2.5 text-sm"
                  >
                    <span>History</span>
                    {historyCounts.total > 0 ? (
                      <span className="text-sm leading-none text-muted-foreground tabular-nums">
                        {historyCounts.total}
                      </span>
                    ) : null}
                  </TabsTab>
                </TabsList>
                {tab === "active" ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    className="h-8 text-muted-foreground"
                    disabled={jobQueue.length === 0}
                    onClick={requestClear}
                  >
                    Clear
                  </Button>
                ) : null}
              </div>
            </Tabs>
          </DialogHeader>

          <div className="flex min-h-0 flex-1 flex-col overflow-hidden px-5 pt-3 pb-5">
            {tab === "active" ? (
              <ScrollArea className="min-h-0 flex-1" scrollFade>
                {jobQueue.length === 0 ? (
                  <p className="py-16 text-center text-sm text-muted-foreground">
                    Queue empty.
                  </p>
                ) : (
                  <DndContext
                    sensors={sensors}
                    collisionDetection={closestCenter}
                    onDragEnd={reorderWaiting}
                    accessibility={dragAccessibility}
                  >
                    <SortableContext
                      items={waitingIds}
                      strategy={verticalListSortingStrategy}
                    >
                      <ul className="space-y-0.5 pe-2">
                        {jobQueue.map((item, index) => (
                          <SortableActiveRow
                            key={item.jobId}
                            item={item}
                            index={index}
                            total={jobQueue.length}
                            blocked={blocked}
                            stepLabel={
                              item.status === "running" ? runningStep : null
                            }
                          />
                        ))}
                      </ul>
                    </SortableContext>
                  </DndContext>
                )}
              </ScrollArea>
            ) : history.length === 0 ? (
              historyLoad.state === "error" ? (
                <HistoryLoadError
                  message={historyLoad.message}
                  onRetry={retryHistory}
                  className="py-16"
                />
              ) : historyLoad.state === "loading" ? (
                <p className="flex items-center justify-center gap-2 py-16 text-sm text-muted-foreground">
                  <Spinner className="size-4" />
                  Loading history…
                </p>
              ) : (
                <p className="py-16 text-center text-sm text-muted-foreground">
                  No finished jobs yet.
                </p>
              )
            ) : (
              <div className="grid min-h-0 flex-1 grid-cols-1 grid-rows-[minmax(0,1fr)_auto] gap-4 overflow-hidden md:grid-cols-[minmax(0,1fr)_minmax(0,1.15fr)] md:grid-rows-[minmax(0,1fr)] md:gap-5">
                <div className="flex min-h-0 flex-col gap-2 md:row-span-1">
                  {historyLoad.state === "error" ? (
                    <HistoryLoadError
                      message={historyLoad.message}
                      onRetry={retryHistory}
                    />
                  ) : null}
                  <ScrollArea className="h-full min-h-0 flex-1" scrollFade>
                    <ul className="space-y-0.5 pe-2">
                      {history.map((item) => (
                        <HistoryRow
                          key={item.jobId}
                          item={item}
                          selected={item.jobId === selectedId}
                          onSelect={() => setSelectedId(item.jobId)}
                          onDelete={(shift) => deleteHistory(item.jobId, shift)}
                        />
                      ))}
                    </ul>
                    {historyNext ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        className="mt-1 h-8 w-full text-muted-foreground"
                        disabled={loadingOlder}
                        onClick={loadOlderHistory}
                      >
                        {loadingOlder ? "Loading…" : "Show older"}
                      </Button>
                    ) : null}
                  </ScrollArea>
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    className="h-8 shrink-0 justify-start px-2 text-muted-foreground"
                    disabled={purgeableCount === 0}
                    onClick={() => setConfirmDelete({ id: "", clearAll: true })}
                  >
                    Purge cancelled & failed
                    {purgeableCount > 0 ? (
                      <span className="text-muted-foreground/80 tabular-nums">
                        · {purgeableCount}
                      </span>
                    ) : null}
                  </Button>
                </div>
                <ScrollArea
                  className="h-full min-h-0 border-t border-border/50 pt-4 md:border-t-0 md:border-l md:ps-5 md:pt-0"
                  scrollFade
                >
                  {selected && <HistoryDetail item={selected} />}
                </ScrollArea>
              </div>
            )}
          </div>
        </DialogPopup>
      </Dialog>

      <ClearQueueDialog
        open={clearConfirmOpen}
        onOpenChange={setClearConfirmOpen}
        queue={jobQueue}
        // clearQueue shows its own failure.
        onClear={(waitingOnly) => clearQueue(waitingOnly).catch(() => {})}
      />

      <AlertDialog
        open={confirmDelete != null}
        onOpenChange={(open) => {
          if (!open) setConfirmDelete(null)
        }}
      >
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {confirmDelete?.clearAll
                ? "Purge cancelled & failed?"
                : "Delete history item?"}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {confirmDelete?.clearAll
                ? "Removes cancelled and failed jobs from history. Any images they made go to the Recycle Bin. Completed jobs stay — delete those one at a time."
                : `This job made ${confirmImages === 1 ? "an image" : `${confirmImages} images`}. Keep ${confirmThem} in the gallery, or delete ${confirmThem} too? Deleted images go to the Recycle Bin. Tip: Shift+click removes from history and keeps images.`}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            {confirmDelete?.clearAll ? (
              <AlertDialogClose
                render={<Button variant="destructive" />}
                onClick={() => {
                  setConfirmDelete(null)
                  purgeHistory()
                }}
              >
                Delete
              </AlertDialogClose>
            ) : (
              <>
                <AlertDialogClose
                  render={<Button variant="outline" />}
                  onClick={() => {
                    const target = confirmDelete!
                    setConfirmDelete(null)
                    removeHistory(target.id, false)
                  }}
                >
                  Keep {confirmImages === 1 ? "image" : "images"}
                </AlertDialogClose>
                <AlertDialogClose
                  render={<Button variant="destructive" />}
                  onClick={() => {
                    const target = confirmDelete!
                    setConfirmDelete(null)
                    removeHistory(target.id, true)
                  }}
                >
                  Delete {confirmImages === 1 ? "image" : "images"}
                </AlertDialogClose>
              </>
            )}
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </>
  )
}
