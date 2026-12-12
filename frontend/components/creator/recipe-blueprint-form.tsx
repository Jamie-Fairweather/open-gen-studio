"use client"

import { InfoIcon } from "lucide-react"
import { useEffect } from "react"
import {
  STUDIO_PANEL_GUTTER,
  StudioPanelColumn,
  StudioPanelFooter,
} from "@/components/shell"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import { ARCHES } from "@/lib/creator-arches"
import { cn } from "@/lib/utils"
import { ChangeArchDialog } from "./change-arch-dialog"
import { RecipeDefaultsSection } from "./recipe-defaults-section"
import { convertedNote } from "./recipe-form-helpers"
import { RecipeIdentitySection } from "./recipe-identity-section"
import { RecipeModelsSection } from "./recipe-models-section"
import { UnknownArchNotice } from "./unknown-arch-notice"
import { useRecipeBlueprintForm } from "./use-recipe-blueprint-form"

type RecipeBlueprintFormProps = {
  onSaved: (id: string) => void
  /** When set, load this blueprint and save updates to the same id. */
  editBlueprintId?: string | null
  onEditCleared?: () => void
  onDelete?: () => void
  /** Told whether the form has unsaved changes, each time that changes. */
  onDirtyChange?: (dirty: boolean) => void
}

/** User blueprint editor: identity, model slots, and generate defaults. */
export function RecipeBlueprintForm({
  onSaved,
  editBlueprintId = null,
  onEditCleared,
  onDelete,
  onDirtyChange,
}: RecipeBlueprintFormProps) {
  const form = useRecipeBlueprintForm({
    onSaved,
    editBlueprintId,
    onEditCleared,
  })

  useEffect(() => {
    onDirtyChange?.(form.dirty)
  }, [form.dirty, onDirtyChange])

  return (
    <div className="flex h-full min-h-0 flex-col">
      <ScrollArea className="min-h-0 flex-1" scrollFade>
        <div className={cn("py-4", STUDIO_PANEL_GUTTER)}>
          <StudioPanelColumn className="gap-4">
            {form.unknownArch != null ? (
              <UnknownArchNotice
                arch={form.unknownArch}
                name={form.name}
                id={form.id}
                disabled={form.busy || form.loadingEdit}
                onConvert={form.convertUnknownArch}
              />
            ) : (
              <>
                {form.convertedFrom != null ? (
                  <Alert variant="info">
                    <InfoIcon />
                    <AlertTitle>Converting to {form.arch.label}</AlertTitle>
                    <AlertDescription>
                      {convertedNote(form.convertedFrom)}
                    </AlertDescription>
                  </Alert>
                ) : null}
                <RecipeIdentitySection
                  editing={form.editing}
                  busy={form.busy}
                  loadingEdit={form.loadingEdit}
                  thumbnailPath={form.thumbnailPath}
                  pendingThumb={form.pendingThumb}
                  onPickThumbnail={form.pickThumbnail}
                  onClearThumbnail={form.clearThumbnail}
                  name={form.name}
                  setName={form.setName}
                  id={form.id}
                  setIdTouched={form.setIdTouched}
                  setIdManual={form.setIdManual}
                  idSuggestion={form.idSuggestion}
                  onUseSuggestedId={form.applySuggestedId}
                  archId={form.archId}
                  applyArch={form.applyArch}
                  archHint={form.arch.hint}
                  description={form.description}
                  setDescription={form.setDescription}
                />
                <RecipeModelsSection
                  arch={form.arch}
                  models={form.models}
                  updateModelUrl={form.updateModelUrl}
                  resolveModelRow={form.resolveModelRow}
                />
                <RecipeDefaultsSection
                  archId={form.arch.id}
                  arch={form.arch}
                  sampler={form.sampler}
                  setSampler={form.setSampler}
                  scheduler={form.scheduler}
                  setScheduler={form.setScheduler}
                  steps={form.steps}
                  setSteps={form.setSteps}
                  cfg={form.cfg}
                  setCfg={form.setCfg}
                  guidance={form.guidance}
                  setGuidance={form.setGuidance}
                  allowNegative={form.allowNegative}
                  setAllowNegative={form.setAllowNegative}
                />
              </>
            )}
          </StudioPanelColumn>
        </div>
      </ScrollArea>

      <StudioPanelFooter>
        <p className="min-w-0 truncate text-xs text-muted-foreground">
          {form.loadingEdit
            ? "Loading blueprint…"
            : form.editing
              ? `Editing · ${form.footerStatus}`
              : form.footerStatus}
        </p>
        <div className="flex shrink-0 items-center gap-2">
          {form.editing && onDelete ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={form.busy || form.loadingEdit}
              className="text-destructive"
              onClick={onDelete}
            >
              Delete
            </Button>
          ) : null}
          <Button
            type="button"
            size="sm"
            // A pack of an unknown arch is read-only; it can still be deleted.
            disabled={form.busy || form.loadingEdit || form.unknownArch != null}
            onClick={() => {
              // handleSave shows its own failure.
              form.handleSave().catch(() => {})
            }}
          >
            {form.busy
              ? "Saving…"
              : form.editing
                ? "Save changes"
                : "Save blueprint"}
          </Button>
        </div>
      </StudioPanelFooter>

      <ChangeArchDialog
        nextArchLabel={
          form.pendingArch
            ? (ARCHES.find((a) => a.key === form.pendingArch)?.label ??
              form.pendingArch)
            : null
        }
        onConfirm={form.confirmArchChange}
        onClose={form.cancelArchChange}
      />
    </div>
  )
}
