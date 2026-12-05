"use client"

import { useMemo } from "react"
import { LicenseNote } from "@/components/catalog/license-info"
import {
  Select,
  SelectItem,
  SelectPopup,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import type { UpscaleModelInfo } from "@/lib/host"
import { RefineInstallButton } from "./refine-install-button"
import { RefineSelectLabel } from "./refine-select-label"

/** Upscale-model picker props: catalog, install status, and output-size readout. */
export type RefineModelSelectProps = {
  models: UpscaleModelInfo[]
  selected: UpscaleModelInfo | undefined
  installingId: string | null
  queuedIds: string[]
  pendingIds: string[]
  modelInstalling: boolean
  modelQueued: boolean
  modelBusy: boolean
  disabled?: boolean
  onModelIdChange: (id: string) => void
  onInstallModel: (id: string) => void
  width?: number
  height?: number
  outW: number | null
  outH: number | null
  /** Name of the selected restore model, or null for a plain upscale model. */
  restorer: "SUPIR" | "SeedVR2" | null
  usduEnabled: boolean
  effectiveScale: number
}

/** Upscale-model picker; install status lives in the option label. Shows output size when dimensions are known. */
export function RefineModelSelect({
  models,
  selected,
  installingId,
  queuedIds,
  pendingIds,
  modelInstalling,
  modelQueued,
  modelBusy,
  disabled,
  onModelIdChange,
  onInstallModel,
  width,
  height,
  outW,
  outH,
  restorer,
  usduEnabled,
  effectiveScale,
}: RefineModelSelectProps) {
  const selectItems = useMemo(
    () =>
      models.map((m) => {
        const tag =
          m.kind === "supir"
            ? "SUPIR"
            : m.name.startsWith("4x Nomos")
              ? "Nomos"
              : null
        const base = tag ? `${m.name} (${tag})` : m.name
        const downloading =
          installingId === m.id ||
          (pendingIds.includes(m.id) && !queuedIds.includes(m.id))
        const queued = queuedIds.includes(m.id) && installingId !== m.id
        const status = m.ready
          ? null
          : downloading
            ? "downloading"
            : queued
              ? "queued"
              : "needs download"
        return {
          value: m.id,
          label: status ? `${base} · ${status}` : base,
        }
      }),
    [models, installingId, queuedIds, pendingIds]
  )
  const selectValue =
    selectItems.find((i) => i.value === selected?.id) ?? selectItems[0] ?? null

  return (
    <>
      {/* A div, not a label: a wrapping label sent caption clicks to the first button inside. */}
      <div className="flex flex-col gap-1">
        <Select
          items={selectItems}
          value={selectValue}
          onValueChange={(item) => {
            if (item) onModelIdChange(item.value)
          }}
          disabled={disabled || models.length === 0}
        >
          <RefineSelectLabel>Upscale model</RefineSelectLabel>
          <div className="flex items-center gap-1.5">
            <SelectTrigger size="sm" className="min-w-0 flex-1">
              <SelectValue />
            </SelectTrigger>
            <SelectPopup alignItemWithTrigger={false}>
              {selectItems.map((item) => (
                <SelectItem key={item.value} value={item}>
                  {item.label}
                </SelectItem>
              ))}
            </SelectPopup>
            {selected && !selected.ready ? (
              <RefineInstallButton
                installing={modelInstalling}
                queued={modelQueued}
                busy={modelBusy}
                disabled={disabled}
                downloadLabel={`Download ${selected.name}`}
                downloadAriaLabel={`Download ${selected.name}`}
                queuedAriaLabel={`${selected.name} queued`}
                installingAriaLabel={`Downloading ${selected.name}`}
                onInstall={() => onInstallModel(selected.id)}
              />
            ) : null}
          </div>
        </Select>
        {selected?.description ? (
          <span className="text-3xs text-muted-foreground">
            {selected.description}
          </span>
        ) : null}
        <LicenseNote license={selected?.license} />
      </div>

      {outW && outH && width && height ? (
        <p className="font-mono text-3xs text-muted-foreground tabular-nums">
          {width}×{height} → {outW}×{outH}
          {restorer
            ? ` · ${restorer} ${effectiveScale}×`
            : usduEnabled
              ? ` · Ultimate SD Upscale ${effectiveScale}×`
              : ` · ${effectiveScale}× upscale`}
        </p>
      ) : null}
    </>
  )
}
