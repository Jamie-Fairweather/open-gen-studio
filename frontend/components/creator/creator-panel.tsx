"use client"

import {
  ArrowLeftIcon,
  FolderOpenIcon,
  ImageIcon,
  LayersIcon,
  PlusIcon,
} from "lucide-react"
import { useCallback, useEffect, useState } from "react"
import { CreatorLoraForm } from "./creator-lora-form"
import { RecipeBlueprintForm } from "./recipe-blueprint-form"
import { useStudioStore } from "@/components/studio/store"
import {
  DiscardChangesDialog,
  STUDIO_PANEL_GUTTER,
  StudioPanel,
  StudioPanelHeader,
} from "@/components/shell"
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import { Tabs, TabsList, TabsTab } from "@/components/ui/tabs"
import { notifyUninstallSummary } from "@/lib/catalog-install"
import { archLabel } from "@/lib/creator-arches"
import {
  deleteUserBlueprint,
  deleteUserLora,
  listBlueprints,
  listLoras,
  openUserBlueprintsDir,
  openUserLorasDir,
  packThumbnailSrc,
  type Blueprint,
  type LoraPack,
} from "@/lib/host"
import { notifyError, notifySuccess } from "@/lib/notify"
import { cn } from "@/lib/utils"

type CreatorMode = "blueprint" | "lora"
type CreatorView = "list" | "editor"

const LIST_MAX = "max-w-5xl"

type CreatorPanelProps = {
  onBlueprintsChanged: () => void
  editBlueprintId?: string | null
  onEditCleared?: () => void
}

/**
 * Creator home: user blueprints and LoRA packs, list or editor. Leaving an editor with
 * unsaved changes (Back, a new edit target, or the studio nav) asks "Discard changes?".
 */
export function CreatorPanel({
  onBlueprintsChanged,
  editBlueprintId = null,
  onEditCleared,
}: CreatorPanelProps) {
  const [mode, setMode] = useState<CreatorMode>("blueprint")
  const [view, setView] = useState<CreatorView>(() =>
    editBlueprintId ? "editor" : "list"
  )
  const [selectedBlueprintId, setSelectedBlueprintId] = useState<string | null>(
    editBlueprintId
  )
  const [selectedLoraId, setSelectedLoraId] = useState<string | null>(null)
  const [creating, setCreating] = useState(false)
  const [userBlueprints, setUserBlueprints] = useState<Blueprint[] | null>(null)
  const [userLoras, setUserLoras] = useState<LoraPack[] | null>(null)
  const [pendingDelete, setPendingDelete] = useState<{
    kind: CreatorMode
    id: string
    name: string
  } | null>(null)
  const [editorDirty, setEditorDirty] = useState(false)
  // What to do once the user agrees to discard unsaved changes.
  const [pendingLeave, setPendingLeave] = useState<(() => void) | null>(null)
  const setUnsavedEdits = useStudioStore((s) => s.setUnsavedEdits)

  // Let the studio nav ask before leaving the page with unsaved changes.
  useEffect(() => {
    setUnsavedEdits(editorDirty)
  }, [editorDirty, setUnsavedEdits])
  useEffect(() => () => setUnsavedEdits(false), [setUnsavedEdits])

  /** Run `leave` now, or after "Discard changes?" when the editor has unsaved changes. */
  function guardLeave(leave: () => void) {
    if (editorDirty) {
      setPendingLeave(() => leave)
    } else {
      leave()
    }
  }

  const refreshBlueprints = useCallback(() => {
    void listBlueprints()
      .then((all) => {
        setUserBlueprints(
          all
            .filter((bp) => bp.source === "user")
            .toSorted((a, b) => a.name.localeCompare(b.name))
        )
      })
      .catch((e) => {
        notifyError(e instanceof Error ? e.message : String(e), "Blueprints")
        setUserBlueprints([])
      })
  }, [])

  const refreshLoras = useCallback(() => {
    void listLoras()
      .then((all) => {
        setUserLoras(
          all
            .filter((p) => p.source === "user")
            .toSorted((a, b) => a.name.localeCompare(b.name))
        )
      })
      .catch((e) => {
        notifyError(e instanceof Error ? e.message : String(e), "LoRAs")
        setUserLoras([])
      })
  }, [])

  useEffect(() => {
    refreshBlueprints()
    refreshLoras()
  }, [refreshBlueprints, refreshLoras])

  // Deep-link into a blueprint editor when the parent passes editBlueprintId.
  const [prevEditBlueprintId, setPrevEditBlueprintId] =
    useState(editBlueprintId)
  if (editBlueprintId !== prevEditBlueprintId) {
    setPrevEditBlueprintId(editBlueprintId)
    if (editBlueprintId) {
      const target = editBlueprintId
      guardLeave(() => openBlueprintEditor(target))
    }
  }

  function openBlueprintEditor(id: string) {
    setEditorDirty(false)
    setMode("blueprint")
    setSelectedBlueprintId(id)
    setCreating(false)
    setView("editor")
  }

  function goToList() {
    setEditorDirty(false)
    setView("list")
    setCreating(false)
    setSelectedBlueprintId(null)
    setSelectedLoraId(null)
    onEditCleared?.()
    refreshBlueprints()
    refreshLoras()
  }

  function openCreate() {
    setCreating(true)
    if (mode === "blueprint") {
      setSelectedBlueprintId(null)
      onEditCleared?.()
    } else {
      setSelectedLoraId(null)
    }
    setView("editor")
  }

  function openEdit(id: string) {
    setCreating(false)
    if (mode === "blueprint") {
      setSelectedBlueprintId(id)
    } else {
      setSelectedLoraId(id)
    }
    setView("editor")
  }

  function handleModeChange(next: string | number | null) {
    if (next !== "blueprint" && next !== "lora") return
    guardLeave(() => {
      setEditorDirty(false)
      setMode(next)
      setView("list")
      setCreating(false)
      setSelectedBlueprintId(null)
      setSelectedLoraId(null)
      onEditCleared?.()
    })
  }

  async function handleReveal() {
    try {
      const path =
        mode === "blueprint"
          ? await openUserBlueprintsDir()
          : await openUserLorasDir()
      notifySuccess(
        mode === "blueprint" ? "User blueprints folder" : "User LoRAs folder",
        path
      )
    } catch (e) {
      notifyError(e instanceof Error ? e.message : String(e))
    }
  }

  async function confirmDelete() {
    const { kind, id, name } = pendingDelete!
    try {
      if (kind === "blueprint") {
        const summary = await deleteUserBlueprint(id)
        notifyUninstallSummary(`${name} deleted`, summary, "delete")
        goToList()
        refreshBlueprints()
        onBlueprintsChanged()
      } else {
        const summary = await deleteUserLora(id)
        notifyUninstallSummary(`${name} deleted`, summary, "delete")
        useStudioStore
          .getState()
          .setLoraStack((prev) => prev.filter((entry) => entry.id !== id))
        goToList()
        refreshLoras()
      }
      setPendingDelete(null)
    } catch (e) {
      notifyError(e instanceof Error ? e.message : String(e), "Delete")
    }
  }

  const listLoading =
    mode === "blueprint" ? userBlueprints == null : userLoras == null
  const blueprints = userBlueprints ?? []
  const loras = userLoras ?? []
  const editingId = mode === "blueprint" ? selectedBlueprintId : selectedLoraId
  const inEditor = view === "editor"

  const listDescription = mode === "blueprint" ? "My blueprints" : "My LoRAs"
  const editorDescription = creating
    ? mode === "blueprint"
      ? "New blueprint"
      : "New LoRA"
    : editingId
      ? `Editing ${editingId}`
      : listDescription

  return (
    <StudioPanel>
      <StudioPanelHeader
        title="Creator"
        description={inEditor ? editorDescription : listDescription}
        // The card grid is wider than the editor column; line up with whichever shows.
        maxWidth={inEditor ? undefined : LIST_MAX}
        action={
          <div className="flex shrink-0 items-center gap-2">
            {inEditor ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="before:hidden"
                onClick={() => guardLeave(goToList)}
              >
                <ArrowLeftIcon />
                Back
              </Button>
            ) : null}
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="before:hidden"
              onClick={() => void handleReveal()}
            >
              <FolderOpenIcon />
              Reveal folder
            </Button>
          </div>
        }
      />

      {inEditor ? (
        <div className="min-h-0 flex-1">
          {mode === "blueprint" ? (
            <RecipeBlueprintForm
              key={selectedBlueprintId ?? "new"}
              editBlueprintId={selectedBlueprintId}
              onEditCleared={goToList}
              onDirtyChange={setEditorDirty}
              onSaved={(id) => {
                setCreating(false)
                setSelectedBlueprintId(id)
                refreshBlueprints()
                onBlueprintsChanged()
              }}
              onDelete={
                selectedBlueprintId
                  ? () => {
                      const bp = userBlueprints?.find(
                        (b) => b.id === selectedBlueprintId
                      )
                      setPendingDelete({
                        kind: "blueprint",
                        id: selectedBlueprintId,
                        name: bp?.name ?? selectedBlueprintId,
                      })
                    }
                  : undefined
              }
            />
          ) : (
            <CreatorLoraForm
              key={selectedLoraId ?? "new"}
              editLoraId={selectedLoraId}
              onEditCleared={goToList}
              onDirtyChange={setEditorDirty}
              onSaved={(pack) => {
                setCreating(false)
                setSelectedLoraId(pack.id)
                refreshLoras()
              }}
              onDelete={
                selectedLoraId
                  ? () => {
                      const pack = userLoras?.find(
                        (p) => p.id === selectedLoraId
                      )
                      setPendingDelete({
                        kind: "lora",
                        id: selectedLoraId,
                        name: pack?.name ?? selectedLoraId,
                      })
                    }
                  : undefined
              }
            />
          )}
        </div>
      ) : (
        <>
          <div
            className={cn(
              "shrink-0 border-b border-border/60 py-2",
              STUDIO_PANEL_GUTTER
            )}
          >
            <div className={cn("mx-auto w-full", LIST_MAX)}>
              <Tabs
                value={mode}
                onValueChange={handleModeChange}
                className="gap-0"
              >
                <TabsList variant="underline" className="gap-1">
                  <TabsTab value="blueprint" className="h-8 px-2.5 text-sm">
                    Blueprint
                  </TabsTab>
                  <TabsTab value="lora" className="h-8 px-2.5 text-sm">
                    LoRA
                  </TabsTab>
                </TabsList>
              </Tabs>
            </div>
          </div>

          <div className="relative min-h-0 flex-1">
            <ScrollArea className="h-full" scrollFade>
              <div className={cn("py-4", STUDIO_PANEL_GUTTER)}>
                <div className={cn("mx-auto w-full", LIST_MAX)}>
                  {listLoading ? (
                    <p className="py-12 text-center text-sm text-muted-foreground">
                      Loading…
                    </p>
                  ) : (
                    <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
                      <button
                        type="button"
                        onClick={openCreate}
                        className="flex flex-col overflow-hidden rounded-xl border border-dashed border-border/80 bg-card/40 text-left transition-colors hover:border-white/25 hover:bg-card/70"
                      >
                        {/* A button holds phrasing content only: spans, no heading. */}
                        <span className="relative flex aspect-[4/3] w-full items-center justify-center bg-muted/40">
                          <PlusIcon className="size-10 text-muted-foreground" />
                        </span>
                        <span className="flex flex-1 flex-col gap-1 p-3">
                          <span className="leading-tight font-medium">
                            Create new
                          </span>
                          <span className="text-xs text-muted-foreground">
                            {mode === "blueprint"
                              ? "New blueprint. Saves as Mine."
                              : "Add a LoRA pack for your stack"}
                          </span>
                        </span>
                      </button>

                      {mode === "blueprint"
                        ? blueprints.map((bp) => (
                            <CreatorBlueprintCard
                              key={bp.id}
                              bp={bp}
                              onSelect={() => openEdit(bp.id)}
                            />
                          ))
                        : loras.map((pack) => (
                            <CreatorLoraCard
                              key={pack.id}
                              pack={pack}
                              onSelect={() => openEdit(pack.id)}
                            />
                          ))}
                    </div>
                  )}

                  {!listLoading &&
                  (mode === "blueprint"
                    ? blueprints.length === 0
                    : loras.length === 0) ? (
                    <p className="mt-4 text-center text-sm text-muted-foreground">
                      None yet — use Create new to start.
                    </p>
                  ) : null}
                </div>
              </div>
            </ScrollArea>
          </div>
        </>
      )}

      <DiscardChangesDialog
        open={pendingLeave != null}
        onDiscard={() => pendingLeave?.()}
        onClose={() => setPendingLeave(null)}
      />

      <AlertDialog
        open={pendingDelete != null}
        onOpenChange={(open) => {
          if (!open) setPendingDelete(null)
        }}
      >
        <AlertDialogPopup>
          <AlertDialogHeader>
            <AlertDialogTitle>
              Delete {pendingDelete?.kind === "lora" ? "LoRA" : "blueprint"}?
            </AlertDialogTitle>
            <AlertDialogDescription>
              Remove{" "}
              <span className="font-medium text-foreground">
                {pendingDelete?.name}
              </span>{" "}
              from Creator. Weight files it downloaded are removed; files other
              models still use, or are still downloading, are kept. Its own
              download is cancelled.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogClose render={<Button variant="outline" />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose
              render={<Button variant="destructive" />}
              onClick={() => void confirmDelete()}
            >
              Delete
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </StudioPanel>
  )
}

/** Card frame. `relative` anchors the title button's whole-card hit area. */
const CREATOR_CARD =
  "group relative flex flex-col overflow-hidden rounded-xl border border-border bg-card text-left transition-colors hover:border-white/20 has-focus-visible:ring-[3px] has-focus-visible:ring-ring/40"
/** Picture area of a card: decorative, so it is not a control of its own. */
const CREATOR_CARD_THUMB =
  "relative aspect-[4/3] w-full overflow-hidden bg-muted"

/**
 * The card's one control: a button inside its heading, named by the pack's name. Its
 * `::after` covers the whole card, so a click anywhere (picture included) opens the pack
 * while Tab and screen readers meet a single, named button.
 */
function CreatorCardTitle({
  name,
  onSelect,
}: {
  name: string
  onSelect: () => void
}) {
  return (
    <h2 className="leading-tight font-medium">
      <button
        type="button"
        className="block w-full cursor-pointer truncate text-left outline-none after:absolute after:inset-0"
        onClick={onSelect}
      >
        {name}
      </button>
    </h2>
  )
}

function CreatorBlueprintCard({
  bp,
  onSelect,
}: {
  bp: Blueprint
  onSelect: () => void
}) {
  return (
    <article className={CREATOR_CARD}>
      <div className={CREATOR_CARD_THUMB}>
        {bp.thumbnailPath ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={packThumbnailSrc(bp.thumbnailPath)}
            alt=""
            className="absolute inset-0 size-full object-cover motion-safe:transition-transform motion-safe:duration-300 motion-safe:group-hover:scale-[1.02]"
          />
        ) : (
          <div className="absolute inset-0 flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-950">
            <ImageIcon className="size-10 text-muted-foreground opacity-40 transition-opacity group-hover:opacity-70" />
          </div>
        )}
        <div className="absolute inset-x-0 bottom-0 flex flex-wrap gap-1.5 p-2">
          {bp.arch ? (
            <Badge
              variant="secondary"
              className="rounded-md bg-black/55 text-[10px] text-white backdrop-blur-sm"
            >
              {archLabel(bp.arch)}
            </Badge>
          ) : null}
        </div>
      </div>
      <div className="flex flex-1 flex-col gap-1 p-3">
        <CreatorCardTitle name={bp.name} onSelect={onSelect} />
        <p className="truncate font-mono text-[11px] text-muted-foreground">
          {bp.id}
        </p>
        {bp.description ? (
          <p className="line-clamp-2 text-xs leading-snug text-muted-foreground">
            {bp.description}
          </p>
        ) : null}
      </div>
    </article>
  )
}

function CreatorLoraCard({
  pack,
  onSelect,
}: {
  pack: LoraPack
  onSelect: () => void
}) {
  const archLabelText =
    pack.arches.length <= 3
      ? pack.arches.join(", ")
      : `${pack.arches.length} arches`

  return (
    <article className={CREATOR_CARD}>
      <div className={CREATOR_CARD_THUMB}>
        {pack.thumbnailPath ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={packThumbnailSrc(pack.thumbnailPath)}
            alt=""
            className="absolute inset-0 size-full object-cover motion-safe:transition-transform motion-safe:duration-300 motion-safe:group-hover:scale-[1.02]"
          />
        ) : (
          <div className="absolute inset-0 flex items-center justify-center bg-gradient-to-br from-zinc-800 to-zinc-950">
            <LayersIcon className="size-10 text-muted-foreground opacity-40 transition-opacity group-hover:opacity-70" />
          </div>
        )}
        <div className="absolute inset-x-0 bottom-0 flex flex-wrap gap-1.5 p-2">
          {archLabelText ? (
            <Badge
              variant="secondary"
              className="rounded-md bg-black/55 text-[10px] text-white backdrop-blur-sm"
            >
              {archLabelText}
            </Badge>
          ) : null}
        </div>
      </div>
      <div className="flex flex-1 flex-col gap-1 p-3">
        <CreatorCardTitle name={pack.name} onSelect={onSelect} />
        <p className="truncate font-mono text-[11px] text-muted-foreground">
          {pack.id}
        </p>
        <p className="font-mono text-[11px] text-muted-foreground">
          {pack.variantsReady}/{pack.variantCount} files
        </p>
      </div>
    </article>
  )
}
