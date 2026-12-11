"use client"

import { CheckIcon, DownloadIcon } from "lucide-react"
import { useEffect, useMemo, useState } from "react"
import { formatPct, jobPct } from "@/components/catalog/download-progress"
import { LicenseLine } from "@/components/catalog/license-info"
import {
  selectControlModelBusyIds,
  selectUpscaleBusyIds,
} from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import {
  Progress,
  ProgressIndicator,
  ProgressTrack,
} from "@/components/ui/progress"
import { isInstalled } from "@/lib/blueprint-helpers"
import { downloadJobFor } from "@/lib/catalog-install"
import { parseChatParts, partsInstallModel } from "@/lib/chat/result"
import { formatBytes } from "@/lib/format"
import type {
  ChatMessage,
  DownloadJobView,
  InstallModelPart,
  ModelLicense,
  ModelPurpose,
} from "@/lib/host"

/** The card's first sentence: what the tool needed the model for. */
const NEEDS: Record<ModelPurpose, string> = {
  generate: "Making pictures needs a Blueprint first.",
  edit: "Editing pictures needs a Blueprint that can edit.",
  inpaint: "Repainting an area needs this chat's Blueprint.",
  selectArea: "Finding the area to repaint needs a model first.",
  removeBackground: "Removing the background needs a model first.",
  upscale: "Making a picture bigger needs an upscaler.",
  refine: "Adding fine detail needs a plain upscaler.",
}

/** What the card shows of the Catalog row a part names, live from the store's lists. */
type CatalogRowState = {
  /** The row's name now, else the one the turn saved. */
  name: string
  /** Every file is installed. */
  ready: boolean
  /** Its install was asked for and hasn't finished: waiting, running or paused. */
  busy: boolean
  /** The download job installing it, if there is one. */
  job: DownloadJobView | null
  license: ModelLicense | null | undefined
  /** Its download size, when known. */
  sizeBytes: number | null
}

/**
 * The state of the Catalog row `part` names, from the same lists and download queue the
 * Catalog and Image mode read, so an install started anywhere shows here too.
 */
function useCatalogRow(part: InstallModelPart): CatalogRowState {
  const upscalers = useStudioStore((s) => s.upscaleModels)
  const controlModels = useStudioStore((s) => s.controlModelsCatalog)
  const loadControlModels = useStudioStore((s) => s.loadControlModels)
  const blueprints = useStudioStore((s) => s.blueprints)
  const snapshot = useStudioStore((s) => s.downloadSnapshot)
  const upscaleBusy = useStudioSelector(selectUpscaleBusyIds)
  const controlBusy = useStudioSelector(selectControlModelBusyIds)

  const needsControlModels = part.kind === "control-model"
  useEffect(() => {
    // Chat may open before anything listed the ControlNet catalog. Its load shows its
    // own failure.
    if (needsControlModels && controlModels === null) {
      loadControlModels().catch(() => {})
    }
  }, [needsControlModels, controlModels, loadControlModels])

  const job = downloadJobFor(snapshot, part.kind, part.id)
  const base = { job, sizeBytes: part.sizeBytes }
  switch (part.kind) {
    case "upscale": {
      const model = upscalers.find((m) => m.id === part.id)
      return {
        ...base,
        name: model?.name ?? part.name,
        ready: model?.ready === true,
        busy: job !== null || upscaleBusy.includes(part.id),
        license: model?.license,
      }
    }
    case "control-model": {
      const model = controlModels?.find((m) => m.id === part.id)
      return {
        ...base,
        name: model?.name ?? part.name,
        ready: model?.ready === true,
        busy: job !== null || controlBusy.includes(part.id),
        license: model?.license,
      }
    }
    case "blueprint": {
      const bp = blueprints.find((b) => b.id === part.id)
      return {
        ...base,
        name: bp?.name ?? part.name,
        ready: bp ? isInstalled(bp) : false,
        busy: job !== null,
        license: bp?.license,
        sizeBytes: bp?.totalSizeBytes ?? part.sizeBytes,
      }
    }
  }
}

/** The line under the progress bar while `job` installs the model (`pct` done, if known). */
function jobLine(job: DownloadJobView, pct: number | null): string {
  if (job.status === "paused") return "Paused in Downloads."
  if (job.status !== "running") return "Waiting to start…"
  return pct === null ? "Installing…" : `Installing… ${formatPct(pct)}`
}

/** Props for {@link InstallModel}. */
export type InstallModelProps = {
  /** The reply, whose parts may name a model to install. */
  message: ChatMessage
}

/**
 * The Install card a tool stopped on: the model it needs (WeVisOne-VL, an upscaler, a
 * Blueprint) isn't installed, so the reply names the one to get (#476). **Install** starts
 * the same Catalog install as that row's own card (`installCatalogRow`), with its Hugging
 * Face token and licence dialogs, and the card follows the download until the model is
 * ready; then the user asks again. The agent can't install anything itself, so the button
 * is the only way from the chat. Nothing for a message that names no model.
 */
export function InstallModel({ message }: InstallModelProps) {
  const isReply = message.role === "assistant"
  const partsJson = message.partsJson
  // Parsed once per reply, not on every download tick.
  const part = useMemo(
    () => (isReply ? partsInstallModel(parseChatParts(partsJson)) : null),
    [isReply, partsJson]
  )
  // Only a reply that names a model follows the lists and the download queue.
  return part ? <InstallModelCard part={part} /> : null
}

/**
 * The Install card for `part`, live from the store: a reply's (via {@link InstallModel}),
 * or the composer's when no installed Blueprint can edit (`ChatModelInstall`).
 */
export function InstallModelCard({ part }: { part: InstallModelPart }) {
  const install = useStudioStore((s) => s.installCatalogRow)
  const [starting, setStarting] = useState(false)
  const row = useCatalogRow(part)

  const { name, ready, job, license, sizeBytes } = row
  const busy = row.busy || starting
  const pct = job?.status === "running" ? jobPct(job) : null

  return (
    <div
      role="group"
      aria-label="Install a model"
      className="flex max-w-120 flex-col items-start gap-2 rounded-lg border border-border bg-muted/40 px-3 py-2.5"
    >
      <p className="flex items-start gap-2 text-sm leading-relaxed text-foreground">
        {ready ? (
          <CheckIcon
            aria-hidden
            className="mt-0.5 size-4 shrink-0 text-success-foreground"
          />
        ) : (
          <DownloadIcon
            aria-hidden
            className="mt-0.5 size-4 shrink-0 text-muted-foreground"
          />
        )}
        <span>
          {ready
            ? `${name} is installed. Ask again.`
            : `${NEEDS[part.purpose]} Install ${name}, then ask again.`}
        </span>
      </p>
      {ready ? null : (
        <>
          <LicenseLine license={license} className="pl-6" />
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 pl-6">
            <Button
              size="sm"
              disabled={busy}
              onClick={() => {
                setStarting(true)
                // Each row's install shows its own failure, and a token or licence
                // dialog opens over the chat when the model needs one.
                install({ kind: part.kind, id: part.id })
                  .catch(() => {})
                  .finally(() => setStarting(false))
              }}
            >
              {busy ? "Installing…" : `Install ${name}`}
            </Button>
            {sizeBytes && !busy ? (
              <span className="text-xs text-muted-foreground">
                {formatBytes(sizeBytes)}
              </span>
            ) : null}
          </div>
          {job ? (
            <div className="flex w-full flex-col gap-1 pl-6">
              <Progress
                value={pct}
                aria-label={`Installing ${name}`}
                className="gap-0"
              >
                <ProgressTrack>
                  <ProgressIndicator />
                </ProgressTrack>
              </Progress>
              <p
                className="text-xs text-muted-foreground tabular-nums"
                aria-live="polite"
              >
                {jobLine(job, pct)}
              </p>
            </div>
          ) : null}
        </>
      )}
    </div>
  )
}
