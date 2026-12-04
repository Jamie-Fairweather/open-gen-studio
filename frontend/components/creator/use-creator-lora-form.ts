"use client"

import { useEffect, useRef, useState } from "react"
import type { PendingThumbnail } from "./creator-thumbnail-field"
import { isCivitaiModelPage } from "./civitai-links"
import {
  fillVariantRows,
  formatTriggerWords,
  newRow,
  triggerWordsForSave,
  type VariantRow,
} from "./creator-lora-helpers"
import {
  cleanIdInput,
  idSuggestionFromError,
  slugify,
  type IdSuggestion,
} from "./pack-id"
import { archLabel, isRecipeArch } from "@/lib/arch"
import {
  clearUserLoraThumbnail,
  expandCivitaiLoraUrl,
  getLora,
  resolveModelUrl,
  saveUserLora,
  setUserLoraThumbnail,
  type LoraPack,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifySuccess } from "@/lib/notify"

/** Edit target and save/clear callbacks for the user LoRA pack form. */
export type UseCreatorLoraFormArgs = {
  editLoraId?: string | null
  onSaved: (pack: LoraPack) => void
  onEditCleared?: () => void
}

/**
 * Load, CivitAI-expand, and save a user LoRA pack (create or edit).
 *
 * Nothing touches disk before Save: a picked or removed thumbnail waits in form state.
 * An edit keeps what the form doesn't show (strengths, description, a variant's saved
 * file name and folder), and `dirty` says whether leaving now would lose changes.
 */
export function useCreatorLoraForm({
  editLoraId = null,
  onSaved,
  onEditCleared,
}: UseCreatorLoraFormArgs) {
  const [busy, setBusy] = useState(false)
  // Set synchronously so a second click before the re-render cannot start another save.
  const savingRef = useRef(false)
  const [loadingEdit, setLoadingEdit] = useState(() => Boolean(editLoraId))
  const [expanding, setExpanding] = useState(false)
  // The pack as loaded (or last saved): the source for everything the form doesn't show.
  const [saved, setSaved] = useState<LoraPack | null>(null)
  const [name, setName] = useState("")
  const [idManual, setIdManual] = useState("")
  const [idTouched, setIdTouched] = useState(false)
  const [triggerWords, setTriggerWords] = useState("")
  const [variants, setVariants] = useState<VariantRow[]>(() => [newRow()])
  // Thumbnail on disk, plus the unsaved pick or removal that Save applies.
  const [thumbnailPath, setThumbnailPath] = useState<string | null>(null)
  const [pendingThumb, setPendingThumb] = useState<PendingThumbnail | null>(
    null
  )
  const [removeThumb, setRemoveThumb] = useState(false)
  // The last id a save refused as taken, with the free id the backend suggested.
  const [refusedId, setRefusedId] = useState<IdSuggestion | null>(null)
  const editing = Boolean(editLoraId)
  const id = editing || idTouched ? idManual : slugify(name, "lora")
  // Offered only while the Id field still holds the refused id.
  const idSuggestion = !editing && refusedId?.taken === id ? refusedId : null

  // Unsaved-changes tracking: compare the form with a snapshot taken when it was
  // loaded (or opened empty) and after each save.
  const snapshot = JSON.stringify({
    name,
    id,
    triggerWords,
    variants: variants.map((v) => [v.arch, v.url, v.triggerWords]),
    thumb: pendingThumb?.previewUrl ?? null,
    removeThumb,
  })
  const [baseline, setBaseline] = useState<string | null>(null)
  const [captureBaseline, setCaptureBaseline] = useState(!editLoraId)
  if (captureBaseline) {
    setCaptureBaseline(false)
    setBaseline(snapshot)
  }
  const dirty = baseline != null && snapshot !== baseline

  function setIdFromInput(raw: string) {
    setIdManual(cleanIdInput(raw))
  }

  /** Put the suggested free id in the Id field (Save stays a separate click). */
  function applySuggestedId() {
    if (!idSuggestion) return
    setIdTouched(true)
    setIdManual(idSuggestion.suggestion)
    setRefusedId(null)
  }

  /** Show a loaded or just-saved pack and treat it as the unchanged state. */
  function applyPack(pack: LoraPack) {
    setSaved(pack)
    setName(pack.name)
    setIdManual(pack.id)
    setIdTouched(true)
    setTriggerWords(formatTriggerWords(pack.triggerWords))
    setVariants(
      pack.variants.length > 0
        ? pack.variants.map((v) =>
            newRow({
              arch: v.arch,
              url: v.url ?? "",
              triggerWords: formatTriggerWords(v.triggerWords),
            })
          )
        : [newRow()]
    )
    setThumbnailPath(pack.thumbnailPath ?? null)
    setPendingThumb((prev) => {
      if (prev) URL.revokeObjectURL(prev.previewUrl)
      return null
    })
    setRemoveThumb(false)
    setCaptureBaseline(true)
  }

  /** Keep a picked image until Save. */
  function pickThumbnail(next: PendingThumbnail) {
    if (pendingThumb) URL.revokeObjectURL(pendingThumb.previewUrl)
    setPendingThumb(next)
    setRemoveThumb(false)
  }

  /** Drop the pick, and remove the saved image on Save. */
  function clearThumbnail() {
    if (pendingThumb) URL.revokeObjectURL(pendingThumb.previewUrl)
    setPendingThumb(null)
    setRemoveThumb(thumbnailPath != null)
  }

  useEffect(() => {
    if (!editLoraId) return
    let cancelled = false
    void getLora(editLoraId)
      .then((pack) => {
        if (cancelled) return
        applyPack(pack)
        setLoadingEdit(false)
      })
      .catch((e) => {
        if (cancelled) return
        notifyHostError(e, "Couldn't load the LoRA")
        setLoadingEdit(false)
        onEditCleared?.()
      })
    return () => {
      cancelled = true
    }
    // Parent remounts via key when switching create/edit targets.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- onEditCleared is error-path only
  }, [editLoraId])

  /**
   * Expand the CivitAI model page in row `key` into one row per arch, filling empty rows
   * only. Runs only when the user asks (never on paste or blur, never on load), and only
   * for a bare model page: a version or download link already names its file.
   */
  async function fillFromCivitai(key: string) {
    const url = variants.find((r) => r.key === key)?.url.trim() ?? ""
    if (!isCivitaiModelPage(url)) return
    setExpanding(true)
    try {
      const expanded = await expandCivitaiLoraUrl(url)
      // Every input is disabled while expanding, so the rows are still `variants`.
      const result = fillVariantRows(variants, key, expanded.variants)
      setVariants(result.rows)
      if (!name.trim() && expanded.name.trim()) {
        setName(expanded.name.trim())
      }
      const details = [
        result.filled.map(archLabel).join(", "),
        result.kept.length > 0
          ? `kept your links for ${result.kept.map(archLabel).join(", ")}`
          : "",
        expanded.skippedBaseModels.length > 0
          ? `skipped ${expanded.skippedBaseModels.join(", ")}`
          : "",
      ]
        .filter(Boolean)
        .join(" · ")
      if (result.filled.length === 0) {
        notifyError(
          details || "CivitAI had no new model families for this LoRA",
          "Nothing to fill: every model family already has a link"
        )
        return
      }
      notifySuccess(
        `Filled ${result.filled.length} model ${result.filled.length === 1 ? "family" : "families"}`,
        details
      )
    } catch (e) {
      notifyHostError(e, "Couldn't fill from CivitAI")
    } finally {
      setExpanding(false)
    }
  }

  function updateVariant(key: string, patch: Partial<VariantRow>) {
    setVariants((rows) =>
      rows.map((row) => (row.key === key ? { ...row, ...patch } : row))
    )
  }

  /** Save once: the button stays disabled from the first click until the save finishes. */
  async function handleSave() {
    if (savingRef.current) return
    const trimmedName = name.trim()
    const trimmedId = id.trim()
    const filled = variants
      .map((v) => ({
        arch: v.arch.trim(),
        url: v.url.trim(),
        triggerWords: v.triggerWords,
      }))
      .filter((v) => v.url.length > 0)

    if (!trimmedName || !trimmedId) {
      notifyError("Name and id are required", "Save LoRA")
      return
    }
    if (filled.length === 0) {
      notifyError(
        "Add a download URL for at least one model family",
        "Save LoRA"
      )
      return
    }
    const arches = filled.map((v) => v.arch)
    if (new Set(arches).size !== arches.length) {
      notifyError("Each model family can only appear once", "Save LoRA")
      return
    }

    savingRef.current = true
    setBusy(true)
    try {
      const resolvedVariants = await Promise.all(
        filled.map(async (v) => {
          const savedVariant = saved?.variants.find((s) => s.arch === v.arch)
          // This arch's own words; unchanged text keeps the saved list exactly.
          const variantWords = triggerWordsForSave(
            v.triggerWords,
            savedVariant?.triggerWords
          )
          // Unchanged link: keep its saved file name and folder.
          if (savedVariant && savedVariant.url === v.url) {
            return {
              arch: v.arch,
              filename: savedVariant.filename,
              path: savedVariant.path,
              url: savedVariant.url,
              triggerWords: variantWords,
            }
          }
          const fallbackName = `${trimmedId}-${v.arch}.safetensors`
          // The save pins a model page itself, to its newest version that runs on the
          // row's arch: its own, else one of the same family (SDXL for Pony). It also
          // replaces this stand-in file name with that version's.
          if (isCivitaiModelPage(v.url)) {
            return {
              arch: v.arch,
              filename: fallbackName,
              path: "loras",
              url: v.url,
              triggerWords: variantWords,
            }
          }
          const resolved = await resolveModelUrl(
            v.url,
            isRecipeArch(v.arch) ? v.arch : null
          )
          const filename = resolved.filename?.trim() || fallbackName
          return {
            arch: v.arch,
            filename,
            path: "loras",
            url: resolved.downloadUrl || v.url,
            triggerWords: variantWords,
          }
        })
      )
      let pack = await saveUserLora({
        id: trimmedId,
        name: trimmedName,
        description: saved?.description ?? "",
        // Typing the same words back keeps the saved list exactly (even a word with a comma).
        triggerWords: triggerWordsForSave(triggerWords, saved?.triggerWords),
        ...(saved
          ? {
              defaultStrength: saved.defaultStrength,
              strengthMin: saved.strengthMin,
              strengthMax: saved.strengthMax,
            }
          : {}),
        variants: resolvedVariants,
        // A new pack must never replace an existing one with the same id.
        createNew: !editing,
      })
      if (pendingThumb) {
        const path = await setUserLoraThumbnail(trimmedId, pendingThumb.bytes)
        pack = { ...pack, thumbnailPath: path }
      } else if (removeThumb && thumbnailPath) {
        await clearUserLoraThumbnail(trimmedId)
        pack = { ...pack, thumbnailPath: null }
      }
      applyPack(pack)
      notifySuccess("LoRA pack saved", trimmedName)
      onSaved(pack)
    } catch (e) {
      notifyHostError(e, "Couldn't save the LoRA")
      if (!editing) setRefusedId(idSuggestionFromError(trimmedId, e))
    } finally {
      savingRef.current = false
      setBusy(false)
    }
  }

  const usedArches = new Set(variants.map((v) => v.arch))

  return {
    busy,
    loadingEdit,
    expanding,
    editing,
    dirty,
    name,
    setName,
    id,
    setIdTouched,
    setIdManual: setIdFromInput,
    idSuggestion,
    applySuggestedId,
    triggerWords,
    setTriggerWords,
    variants,
    setVariants,
    thumbnailPath: removeThumb ? null : thumbnailPath,
    pendingThumb,
    pickThumbnail,
    clearThumbnail,
    usedArches,
    fillFromCivitai,
    updateVariant,
    handleSave,
  }
}
