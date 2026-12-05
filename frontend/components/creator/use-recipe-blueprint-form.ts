"use client"

import { useEffect, useMemo, useRef, useState } from "react"
import { isCivitaiModelPage } from "./civitai-links"
import type { PendingThumbnail } from "./creator-thumbnail-field"
import {
  cleanIdInput,
  idSuggestionFromError,
  slugify,
  type IdSuggestion,
} from "./pack-id"
import {
  defaultsForSave,
  draftDefaultsError,
  draftsForArch,
  filenameFromUrl,
  hasEnteredModelUrls,
  loadedDefault,
  needsProviderResolve,
  savedModelEntry,
  slotFilename,
  splitSavedModels,
  unknownArchMessage,
  type ModelDraft,
} from "./recipe-form-helpers"
import {
  clearUserBlueprintThumbnail,
  getBlueprint,
  resolveModelUrl,
  saveUserBlueprint,
  setUserBlueprintThumbnail,
  type BlueprintDetail,
} from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notifyError, notifySuccess } from "@/lib/notify"
import {
  ARCHES,
  archDefFor,
  keepsModels,
  type ArchDef,
  type ArchKey,
} from "@/lib/creator-arches"

/** Edit target and save/clear callbacks for the user blueprint form. */
export type UseRecipeBlueprintFormArgs = {
  onSaved: (id: string) => void
  editBlueprintId?: string | null
  onEditCleared?: () => void
}

/**
 * Load and save a user blueprint, resolving provider page URLs to filenames.
 *
 * Nothing touches disk before Save: a picked or removed thumbnail waits in form state.
 * An edit keeps what the form doesn't show (extra models, hand-set defaults, category,
 * …), and `dirty` says whether leaving now would lose changes.
 */
export function useRecipeBlueprintForm({
  onSaved,
  editBlueprintId = null,
  onEditCleared,
}: UseRecipeBlueprintFormArgs) {
  const [busy, setBusy] = useState(false)
  // Set synchronously so a second click before the re-render cannot start another save.
  const savingRef = useRef(false)
  const [loadingEdit, setLoadingEdit] = useState(() => Boolean(editBlueprintId))
  // The pack as loaded for editing: the source for everything the form doesn't show.
  const [saved, setSaved] = useState<BlueprintDetail | null>(null)
  const [name, setName] = useState("")
  const [idManual, setIdManual] = useState("")
  const [idTouched, setIdTouched] = useState(false)
  const [description, setDescription] = useState("")
  // Architecture picker key: the arch id, or `flux:schnell` for a variant.
  const [archId, setArchId] = useState<ArchKey>("z-image")
  const [sampler, setSampler] = useState(ARCHES[0].sampler)
  const [scheduler, setScheduler] = useState(ARCHES[0].scheduler)
  const [models, setModels] = useState<ModelDraft[]>(() =>
    draftsForArch(ARCHES[0])
  )
  // `null` while the field is empty: Save refuses it instead of writing 0.
  const [steps, setSteps] = useState<number | null>(ARCHES[0].defaults.steps)
  const [cfg, setCfg] = useState<number | null>(ARCHES[0].defaults.cfg)
  const [guidance, setGuidance] = useState<number | null>(
    ARCHES[0].defaults.guidance ?? 3.5
  )
  // An arch switch waiting for the user to confirm it may replace entered model URLs.
  const [pendingArch, setPendingArch] = useState<ArchKey | null>(null)
  // The loaded pack's arch when this build doesn't know it (a newer version's model
  // family, or a typo in its manifest). The form has no slots or defaults for it, so
  // the pack opens read-only: a save would rewrite it as another family.
  const [unknownArch, setUnknownArch] = useState<string | null>(null)
  // The unknown arch the user chose to convert away from, until Save writes the new one.
  const [convertedFrom, setConvertedFrom] = useState<string | null>(null)
  const [allowNegative, setAllowNegative] = useState(
    ARCHES[0].capabilities.negative
  )
  // Thumbnail on disk, plus the unsaved pick or removal that Save applies.
  const [thumbnailPath, setThumbnailPath] = useState<string | null>(null)
  const [pendingThumb, setPendingThumb] = useState<PendingThumbnail | null>(
    null
  )
  const [removeThumb, setRemoveThumb] = useState(false)
  // The last id a save refused as taken, with the free id the backend suggested.
  const [refusedId, setRefusedId] = useState<IdSuggestion | null>(null)
  const editing = Boolean(editBlueprintId)

  const arch = useMemo(
    () => ARCHES.find((a) => a.key === archId) ?? ARCHES[0],
    [archId]
  )
  const id = editing || idTouched ? idManual : slugify(name, "blueprint")
  // Offered only while the Id field still holds the refused id.
  const idSuggestion = !editing && refusedId?.taken === id ? refusedId : null

  // Unsaved-changes tracking: compare the form with a snapshot taken when it was
  // loaded (or opened empty) and after each save.
  const snapshot = JSON.stringify({
    name,
    id,
    description,
    archId,
    sampler,
    scheduler,
    models,
    steps,
    cfg,
    guidance,
    allowNegative,
    thumb: pendingThumb?.previewUrl ?? null,
    removeThumb,
    // A conversion is a change even when the picked family's form looks the same.
    convertedFrom,
  })
  const [baseline, setBaseline] = useState<string | null>(null)
  const [captureBaseline, setCaptureBaseline] = useState(!editBlueprintId)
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

  /**
   * Pick another arch (or variant). Its slots and defaults replace the form's, so when
   * that would throw away model URLs the user entered, it waits in `pendingArch` for
   * {@link confirmArchChange}. A variant with the same slots as its arch (Flux.1 →
   * Schnell) keeps them; one with its own models (Flux.2 → Flux.2 [klein]) does not.
   * Ignored while a blueprint loads or saves, and for a read-only pack of an unknown arch.
   */
  function applyArch(nextKey: ArchKey) {
    if (loadingEdit || busy || unknownArch != null || nextKey === archId) return
    const next = ARCHES.find((a) => a.key === nextKey)
    const keeps = next != null && keepsModels(arch, next)
    if (!keeps && hasEnteredModelUrls(arch, models)) {
      setPendingArch(nextKey)
      return
    }
    switchArch(nextKey)
  }

  /** Go ahead with the pending arch switch. */
  function confirmArchChange() {
    if (pendingArch) switchArch(pendingArch)
    setPendingArch(null)
  }

  /** Keep the current arch and the entered URLs. */
  function cancelArchChange() {
    setPendingArch(null)
  }

  /**
   * Open a read-only pack of an unknown arch as `nextKey`, a family the user picked
   * after a warning: the saved models fill that family's slots by role and the saved
   * settings load where they are usable, as if the pack had been saved with it. Nothing
   * is written until Save, which then drops what doesn't fit the new family (other
   * models, other saved defaults), as any arch switch does.
   */
  function convertUnknownArch(nextKey: ArchKey) {
    if (unknownArch == null || !saved || loadingEdit || busy) return
    const next = ARCHES.find((a) => a.key === nextKey)
    if (!next) return
    setConvertedFrom(unknownArch)
    setUnknownArch(null)
    setArchId(next.key)
    fillFromSaved(saved, next)
  }

  /** Sampler, defaults and model slots from a saved pack, read as `archDef`. */
  function fillFromSaved(detail: BlueprintDetail, archDef: ArchDef) {
    setSampler(detail.sampler?.trim() || archDef.sampler)
    setScheduler(detail.scheduler?.trim() || archDef.scheduler)
    setAllowNegative(
      detail.capabilities?.negative ?? archDef.capabilities.negative
    )

    // A missing or unusable saved value (0 from an older save, a negative, …) shows
    // the arch's default instead.
    const defaults = detail.defaults ?? {}
    setSteps(loadedDefault("steps", defaults.steps, archDef.defaults.steps))
    setCfg(loadedDefault("cfg", defaults.cfg, archDef.defaults.cfg))
    setGuidance(
      loadedDefault(
        "guidance",
        defaults.guidance,
        archDef.defaults.guidance ?? 3.5
      )
    )

    const { bySlot } = splitSavedModels(archDef, detail.models ?? [])
    setModels(
      archDef.slots.map((slot) => {
        const entry = bySlot.get(slot.role)
        if (entry) {
          return {
            role: slot.role,
            path: entry.path || slot.path,
            filename: entry.filename ?? "",
            url: entry.url ?? "",
          }
        }
        const url = slot.defaultUrl ?? ""
        return {
          role: slot.role,
          path: slot.path,
          filename: slotFilename(slot, url),
          url,
        }
      })
    )
  }

  function switchArch(nextKey: ArchKey) {
    const next = ARCHES.find((a) => a.key === nextKey) ?? ARCHES[0]
    setArchId(next.key)
    setSampler(next.sampler)
    setScheduler(next.scheduler)
    // A variant with its arch's slots and downloads keeps the models (Schnell).
    if (!keepsModels(arch, next)) setModels(draftsForArch(next))
    setSteps(next.defaults.steps)
    setCfg(next.defaults.cfg)
    setGuidance(next.defaults.guidance ?? 3.5)
    setAllowNegative(next.capabilities.negative)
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
    if (!editBlueprintId) return
    let cancelled = false
    void getBlueprint(editBlueprintId)
      .then((detail) => {
        if (cancelled) return
        // An alias (`sd3`) arrives as its id already. Anything else unknown opens
        // read-only instead of loading as the first arch. A variant's marker in the
        // saved defaults (`fluxVariant: "schnell"`) opens that variant.
        const savedArch = detail.arch?.trim() ?? ""
        const known = archDefFor(savedArch, detail.defaults)
        setUnknownArch(known ? null : savedArch)
        setConvertedFrom(null)
        const archDef = known ?? ARCHES[0]
        setSaved(detail)
        setName(detail.name)
        setIdManual(detail.id)
        setIdTouched(true)
        setDescription(detail.description ?? "")
        setArchId(archDef.key)
        fillFromSaved(detail, archDef)
        setThumbnailPath(detail.thumbnailPath ?? null)
        setPendingThumb((prev) => {
          if (prev) URL.revokeObjectURL(prev.previewUrl)
          return null
        })
        setRemoveThumb(false)
        setCaptureBaseline(true)
      })
      .catch((e) => {
        if (!cancelled) {
          notifyHostError(e, "Could not load blueprint")
          onEditCleared?.()
        }
      })
      .finally(() => {
        if (!cancelled) setLoadingEdit(false)
      })
    return () => {
      cancelled = true
    }
    // Intentionally only re-load when the target id changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- onEditCleared is error-path only
  }, [editBlueprintId])

  function updateModelUrl(index: number, url: string) {
    setModels((prev) => {
      const next = [...prev]
      // The slot's stock download keeps the name it is saved under (FLUX 3's VAE).
      const slot = arch.slots.find((s) => s.role === next[index]?.role)
      const guessed = slotFilename(slot, url)
      const filename =
        needsProviderResolve(url) && !guessed.includes(".") ? "" : guessed
      next[index] = {
        ...next[index],
        url,
        filename,
      }
      return next
    })
  }

  async function resolveModelRow(index: number, url: string) {
    const trimmed = url.trim()
    if (!trimmed || !needsProviderResolve(trimmed)) return
    try {
      const resolved = await resolveModelUrl(trimmed, arch.id)
      setModels((prev) => {
        const next = [...prev]
        if (next[index]?.url.trim() !== trimmed) return prev
        next[index] = {
          ...next[index],
          filename: resolved.filename?.trim() || next[index].filename,
        }
        return next
      })
    } catch (e) {
      notifyHostError(e, "Could not resolve model URL")
    }
  }

  /** Save once: the button stays disabled from the first click until the save finishes. */
  async function handleSave() {
    if (savingRef.current) return
    if (unknownArch != null) {
      notifyError(unknownArchMessage(unknownArch), "Can't save this blueprint")
      return
    }
    const trimmedId = id.trim()
    if (!trimmedId || !name.trim()) {
      notifyError("Name and id are required")
      return
    }
    const defaultsError = draftDefaultsError(arch, { steps, cfg, guidance })
    if (defaultsError) {
      notifyError(defaultsError, "Check Generate defaults")
      return
    }

    savingRef.current = true
    setBusy(true)
    try {
      await saveBlueprint(trimmedId)
    } catch (e) {
      notifyHostError(e, "Couldn't save the Blueprint")
      if (!editing) setRefusedId(idSuggestionFromError(trimmedId, e))
    } finally {
      savingRef.current = false
      setBusy(false)
    }
  }

  async function saveBlueprint(trimmedId: string) {
    // Resolve provider page URLs (CivitAI, …) so filenames are real file names, and pin a
    // CivitAI model page to one version: saved as a page, every install would fetch
    // whatever is newest then, maybe for another base model, under the old filename.
    const resolvedFilenames = new Map<string, string>()
    const pinnedUrls = new Map<string, string>()
    for (const m of models) {
      const url = m.url.trim()
      if (!url || !needsProviderResolve(url)) continue
      const mustPin = isCivitaiModelPage(url)
      const existing = m.filename.trim()
      if (existing.includes(".") && !mustPin) {
        resolvedFilenames.set(url, existing)
        continue
      }
      try {
        const resolved = await resolveModelUrl(url, arch.id)
        if (resolved.filename?.trim()) {
          resolvedFilenames.set(url, resolved.filename.trim())
        }
        if (mustPin && resolved.downloadUrl.trim()) {
          pinnedUrls.set(url, resolved.downloadUrl.trim())
        }
      } catch (e) {
        notifyHostError(e, "Could not resolve model URL")
        return
      }
    }

    for (const slot of arch.slots) {
      const row = models.find((m) => m.role === slot.role)
      const url = row?.url.trim() ?? ""
      const filename =
        resolvedFilenames.get(url) ||
        row?.filename.trim() ||
        filenameFromUrl(url)
      if (slot.required) {
        if (!url) {
          notifyError(`${slot.label} needs a download URL`)
          return
        }
        if (!filename || filename.includes("/") || filename.includes("\\")) {
          notifyError(
            `${slot.label}: could not read a filename from the URL - use a direct file link or a CivitAI model page with a version selected`
          )
          return
        }
      } else if (url && !filename) {
        notifyError(
          `${slot.label}: could not read a filename from the URL - use a direct file link or a CivitAI model page`
        )
        return
      }
    }

    // What the saved pack had that this form doesn't show. Only kept while the arch is
    // unchanged: another arch's extra models or defaults would not fit.
    const keep = saved && saved.arch === arch.id ? saved : null
    const savedModels = splitSavedModels(arch, keep?.models ?? [])

    const modelEntries = [
      ...models
        .map((m) => {
          const typed = m.url.trim()
          const url = pinnedUrls.get(typed) ?? typed
          const before = savedModels.bySlot.get(m.role)
          return {
            role: m.role,
            filename:
              resolvedFilenames.get(typed) ||
              m.filename.trim() ||
              filenameFromUrl(m.url),
            path: m.path,
            url,
            // A checksum belongs to the file: keep it only while the URL is the same.
            sha256:
              before && (before.url ?? "") === url
                ? (before.sha256 ?? null)
                : null,
            gated: false,
          }
        })
        .filter((m) => m.url && m.filename),
      ...savedModels.extras.map(savedModelEntry),
    ]

    const defaults = defaultsForSave(
      arch,
      (keep?.defaults as Record<string, unknown> | undefined) ?? null,
      // The shown fields passed `draftDefaultsError`; a hidden one is never written.
      {
        steps: steps ?? arch.defaults.steps,
        cfg: cfg ?? arch.defaults.cfg,
        guidance: guidance ?? arch.defaults.guidance ?? 3.5,
      }
    )

    await saveUserBlueprint({
      id: trimmedId,
      name: name.trim(),
      category: saved?.category ?? "image",
      description: description.trim(),
      runtime: saved?.runtime?.trim() || "comfyui",
      flowType: saved?.flowType?.trim() || "txt2img",
      arch: arch.id,
      sampler: sampler.trim() || arch.sampler,
      scheduler: scheduler.trim() || arch.scheduler,
      capabilities: {
        ...arch.capabilities,
        negative: arch.capabilities.negative ? allowNegative : false,
      },
      defaults,
      models: modelEntries,
      // A new blueprint must never replace an existing one with the same id.
      createNew: !editing,
    })
    // A later save in this session builds on what was just written, not on the pack as
    // first loaded: extras dropped by an arch switch must not come back on a switch back.
    setSaved(
      (prev) =>
        prev && {
          ...prev,
          arch: arch.id,
          defaults,
          models: modelEntries.map((m) => ({ ...m, ready: false })),
        }
    )
    // Show the pinned links that were saved, so the next save keeps the same versions.
    if (pinnedUrls.size > 0) {
      setModels((prev) =>
        prev.map((m) => {
          const pinned = pinnedUrls.get(m.url.trim())
          const filename = resolvedFilenames.get(m.url.trim())
          return pinned
            ? { ...m, url: pinned, filename: filename ?? m.filename }
            : m
        })
      )
    }
    if (pendingThumb) {
      const path = await setUserBlueprintThumbnail(
        trimmedId,
        pendingThumb.bytes
      )
      URL.revokeObjectURL(pendingThumb.previewUrl)
      setPendingThumb(null)
      setThumbnailPath(path)
    } else if (removeThumb && thumbnailPath) {
      await clearUserBlueprintThumbnail(trimmedId)
      setThumbnailPath(null)
    }
    setRemoveThumb(false)
    // The new family is on disk now: the pack is an ordinary one of it.
    setConvertedFrom(null)
    setCaptureBaseline(true)
    notifySuccess(editing ? "Blueprint updated" : "Blueprint saved", trimmedId)
    onSaved(trimmedId)
  }

  const missingSlots = arch.slots.filter((slot) => {
    if (!slot.required) return false
    const row = models.find((m) => m.role === slot.role)
    return !(
      row?.url.trim() &&
      (row.filename.trim() || filenameFromUrl(row.url))
    )
  })
  const footerStatus = (() => {
    if (unknownArch != null) return "Unknown model family · read-only"
    const parts: string[] = [arch.label]
    if (name.trim()) {
      parts.push(`My blueprints/${id || "…"}`)
    } else {
      parts.push("needs a name")
    }
    if (missingSlots.length > 0) {
      parts.push(
        `${missingSlots.length} model${missingSlots.length === 1 ? "" : "s"} missing`
      )
    } else {
      parts.push("models ready")
    }
    return parts.join(" · ")
  })()

  return {
    busy,
    loadingEdit,
    editing,
    dirty,
    name,
    setName,
    id,
    setIdManual: setIdFromInput,
    setIdTouched,
    idSuggestion,
    applySuggestedId,
    description,
    setDescription,
    archId,
    applyArch,
    unknownArch,
    convertUnknownArch,
    convertedFrom,
    pendingArch,
    confirmArchChange,
    cancelArchChange,
    arch,
    sampler,
    setSampler,
    scheduler,
    setScheduler,
    models,
    updateModelUrl,
    resolveModelRow,
    steps,
    setSteps,
    cfg,
    setCfg,
    guidance,
    setGuidance,
    allowNegative,
    setAllowNegative,
    thumbnailPath: removeThumb ? null : thumbnailPath,
    pendingThumb,
    pickThumbnail,
    clearThumbnail,
    handleSave,
    footerStatus,
    missingSlots,
  }
}
