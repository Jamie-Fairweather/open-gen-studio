"use client"

import { useEffect, useRef, useState } from "react"
import type { PendingThumbnail } from "./creator-thumbnail-field"
import { isCivitaiModelPage } from "./civitai-links"
import {
  fillVariantRows,
  newRow,
  parseTriggerWords,
  type VariantRow,
} from "./creator-lora-helpers"
import { cleanIdInput, slugify } from "./pack-id"
import { isRecipeArch } from "@/lib/arch"
import {
  clearUserLoraThumbnail,
  expandCivitaiLoraUrl,
  getLora,
  resolveModelUrl,
  saveUserLora,
  setUserLoraThumbnail,
  type LoraPack,
} from "@/lib/host"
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
  const editing = Boolean(editLoraId)
  const id = editing || idTouched ? idManual : slugify(name, "lora")

  // Unsaved-changes tracking: compare the form with a snapshot taken when it was
  // loaded (or opened empty) and after each save.
  const snapshot = JSON.stringify({
    name,
    id,
    triggerWords,
    variants: variants.map((v) => [v.arch, v.url]),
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

  /** Show a loaded or just-saved pack and treat it as the unchanged state. */
  function applyPack(pack: LoraPack) {
    setSaved(pack)
    setName(pack.name)
    setIdManual(pack.id)
    setIdTouched(true)
    setTriggerWords(pack.triggerWords.join(", "))
    setVariants(
      pack.variants.length > 0
        ? pack.variants.map((v) => newRow({ arch: v.arch, url: v.url ?? "" }))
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
        notifyError(e instanceof Error ? e.message : String(e), "Load LoRA")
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
        result.filled.join(", "),
        result.kept.length > 0
          ? `kept your links for ${result.kept.join(", ")}`
          : "",
        expanded.skippedBaseModels.length > 0
          ? `skipped ${expanded.skippedBaseModels.join(", ")}`
          : "",
      ]
        .filter(Boolean)
        .join(" · ")
      if (result.filled.length === 0) {
        notifyError(
          details || "CivitAI had no new architectures for this LoRA",
          "Nothing to fill: every architecture already has a link"
        )
        return
      }
      notifySuccess(
        `Filled ${result.filled.length} arch${result.filled.length === 1 ? "" : "es"}`,
        details
      )
    } catch (e) {
      notifyError(e instanceof Error ? e.message : String(e), "CivitAI expand")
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
      }))
      .filter((v) => v.url.length > 0)

    if (!trimmedName || !trimmedId) {
      notifyError("Name and id are required", "Save LoRA")
      return
    }
    if (filled.length === 0) {
      notifyError("Add at least one architecture URL", "Save LoRA")
      return
    }
    const arches = filled.map((v) => v.arch)
    if (new Set(arches).size !== arches.length) {
      notifyError("Each architecture can only appear once", "Save LoRA")
      return
    }

    savingRef.current = true
    setBusy(true)
    try {
      const resolvedVariants = await Promise.all(
        filled.map(async (v) => {
          // Unchanged variant: keep its saved file name, folder and trigger words.
          const before = saved?.variants.find(
            (s) => s.arch === v.arch && s.url === v.url
          )
          if (before) {
            return {
              arch: v.arch,
              filename: before.filename,
              path: before.path,
              url: before.url,
              triggerWords: before.triggerWords,
            }
          }
          // With the row's arch, a model page pins to its newest version for that arch.
          const resolved = await resolveModelUrl(
            v.url,
            isRecipeArch(v.arch) ? v.arch : null
          )
          const filename =
            resolved.filename?.trim() || `${trimmedId}-${v.arch}.safetensors`
          return {
            arch: v.arch,
            filename,
            path: "loras",
            url: resolved.downloadUrl || v.url,
          }
        })
      )
      // Typing the same words back keeps the saved list exactly (even a word with a comma).
      const unchangedWords =
        saved != null && triggerWords === saved.triggerWords.join(", ")
      let pack = await saveUserLora({
        id: trimmedId,
        name: trimmedName,
        description: saved?.description ?? "",
        triggerWords: unchangedWords
          ? saved.triggerWords
          : parseTriggerWords(triggerWords),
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
        const path = await setUserLoraThumbnail(
          trimmedId,
          pendingThumb.bytes,
          pendingThumb.ext
        )
        pack = { ...pack, thumbnailPath: path }
      } else if (removeThumb && thumbnailPath) {
        await clearUserLoraThumbnail(trimmedId)
        pack = { ...pack, thumbnailPath: null }
      }
      applyPack(pack)
      notifySuccess("LoRA pack saved", trimmedName)
      onSaved(pack)
    } catch (e) {
      notifyError(e instanceof Error ? e.message : String(e), "Save LoRA")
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
