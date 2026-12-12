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
import {
  CatalogBadge,
  CatalogCardFacts,
  CatalogCardPicture,
  catalogCardClassName,
} from "@/components/catalog/catalog-card"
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
import { notifyHostError } from "@/lib/host-error"
import { notifySuccess } from "@/lib/notify"
import { cn } from "@/lib/utils"

/** Which list the Creator shows: the user's Blueprints or their LoRA packs. */
export type CreatorMode = "blueprint" | "lora"
type CreatorView = "list" | "editor"

const LIST_MAX = "max-w-5xl"

/** Shown above the user's Blueprints and LoRAs: what they add is theirs to answer for. */
export const CREATOR_RESPONSIBILITY_NOTE =
  "Models you add yourself are your responsibility: follow their license and the law."

type CreatorPanelProps = {
  onBlueprintsChanged: () => void
  editBlueprintId?: string | null
  onEditCleared?: () => void
  /** List to open on: Blueprints (default), or LoRAs (the LoRA picker's "Add a LoRA"). */
  initialMode?: CreatorMode
}

/**
 * Creator home: user blueprints and LoRA packs, list or editor. Leaving an editor with
 * unsaved changes (Back, a new edit target, or the studio nav) asks "Discard changes?".
 */
export function CreatorPanel({
  onBlueprintsChanged,
  editBlueprintId = null,
  onEditCleared,
  initialMode = "blueprint",
}: CreatorPanelProps) {
  const [mode, setMode] = useState<CreatorMode>(
    editBlueprintId ? "blueprint" : initialMode
  )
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
            .filter((bp) => bp.source === "mine")
            .toSorted((a, b) => a.name.localeCompare(b.name))
        )
      })
      .catch((e) => {
        notifyHostError(e, "Couldn't load your Blueprints")
        setUserBlueprints([])
      })
  }, [])

  const refreshLoras = useCallback(() => {
    void listLoras()
      .then((all) => {
        setUserLoras(
          all
            .filter((p) => p.source === "mine")
            .toSorted((a, b) => a.name.localeCompare(b.name))
        )
      })
      .catch((e) => {
        notifyHostError(e, "Couldn't load your LoRAs")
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
      notifyHostError(e, "Couldn't open the folder")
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
      notifyHostError(e, "Couldn't delete it")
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
              onClick={() => {
                // handleReveal shows its own failure.
                handleReveal().catch(() => {})
              }}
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
                  {/* Official Blueprints carry the app's safety checks; these never do. */}
                  <p className="mb-3 text-xs text-muted-foreground">
                    {CREATOR_RESPONSIBILITY_NOTE}
                  </p>
                  {listLoading ? (
                    <p className="py-12 text-center text-sm text-muted-foreground">
                      Loading…
                    </p>
                  ) : (
                    <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
                      <button
                        type="button"
                        onClick={openCreate}
                        className="flex flex-col overflow-hidden rounded-xl border border-dashed border-border/80 bg-card/40 text-left transition-colors hover:border-foreground/25 hover:bg-card/70"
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
              onClick={() => {
                // confirmDelete shows its own failure.
                confirmDelete().catch(() => {})
              }}
            >
              Delete
            </AlertDialogClose>
          </AlertDialogFooter>
        </AlertDialogPopup>
      </AlertDialog>
    </StudioPanel>
  )
}

/**
 * Card frame: the shared catalog card, plus `relative` to anchor the title button's
 * whole-card hit area and a ring while that button has keyboard focus.
 */
const CREATOR_CARD = catalogCardClassName(
  false,
  "group relative has-focus-visible:ring-[3px] has-focus-visible:ring-ring/40"
)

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
      <CatalogCardPicture
        src={bp.thumbnailPath ? packThumbnailSrc(bp.thumbnailPath) : null}
        fallbackIcon={ImageIcon}
        badges={
          bp.arch ? <CatalogBadge>{archLabel(bp.arch)}</CatalogBadge> : null
        }
      />
      <div className="flex flex-1 flex-col gap-1 p-3">
        <CreatorCardTitle name={bp.name} onSelect={onSelect} />
        <CatalogCardFacts className="truncate">{bp.id}</CatalogCardFacts>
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
  // Same wording as the LoRA picker's family badge.
  const familyText =
    pack.arches.length <= 3
      ? pack.arches.map(archLabel).join(", ")
      : `${pack.arches.length} model families`

  return (
    <article className={CREATOR_CARD}>
      <CatalogCardPicture
        src={pack.thumbnailPath ? packThumbnailSrc(pack.thumbnailPath) : null}
        fallbackIcon={LayersIcon}
        badges={familyText ? <CatalogBadge>{familyText}</CatalogBadge> : null}
      />
      <div className="flex flex-1 flex-col gap-1 p-3">
        <CreatorCardTitle name={pack.name} onSelect={onSelect} />
        <CatalogCardFacts className="truncate">{pack.id}</CatalogCardFacts>
        <CatalogCardFacts>
          {pack.variantsReady}/{pack.variantCount} files
        </CatalogCardFacts>
      </div>
    </article>
  )
}
