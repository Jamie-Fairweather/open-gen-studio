"use client"

import { Button } from "@/components/ui/button"
import type { RuntimeInstall, RuntimePinsStatus } from "@/lib/host"

/** Settings card props: Comfy install / start / stop. */
export type SettingsComfyCardProps = {
  comfy: RuntimeInstall | null | undefined
  comfyHealthy: boolean
  runtimeMessage: string | null
  runtimeBusy: boolean
  pins: RuntimePinsStatus | null
  /** Generate / Prompt Tools jobs running or waiting for the GPU. */
  activeJobCount?: number
  onInstallComfy: () => void
  onStartComfy: () => void
  onStopComfy: () => void
}

/** ComfyUI pin/status card. Start, stop, and reinstall are callbacks — not owned here. */
export function SettingsComfyCard({
  comfy,
  comfyHealthy,
  runtimeMessage,
  runtimeBusy,
  pins,
  activeJobCount = 0,
  onInstallComfy,
  onStartComfy,
  onStopComfy,
}: SettingsComfyCardProps) {
  const installed = comfy?.installState === "installed"
  return (
    <div className="rounded-xl border p-4">
      <p className="font-medium">ComfyUI</p>
      {/* Selectable: these details (versions, path) end up in bug reports. */}
      <div className="mt-2 space-y-1 font-mono text-xs text-muted-foreground select-text">
        <p>install: {comfy?.installState ?? "-"}</p>
        <p>status: {comfy?.status ?? "-"}</p>
        <p>healthy: {comfyHealthy ? "yes" : "no"}</p>
        <p>port: {comfy?.port ?? "-"}</p>
        <p>
          expected: {pins?.comfy.expected ?? "-"}
          {pins && !pins.comfy.matches ? " · update pending" : ""}
        </p>
        <p>installed: {pins?.comfy.installed ?? comfy?.version ?? "-"}</p>
        <p className="break-all">path: {comfy?.installPath || "-"}</p>
        {pins?.nodes.map((node) => (
          <p key={node.id}>
            {node.id}: {node.installed ?? "-"}
            {node.matches ? "" : ` (app expects ${node.expected})`}
          </p>
        ))}
      </div>
      <p className="mt-2 text-[11px] text-muted-foreground">
        Engine and managed nodes are pinned by the app. Reinstall installs the
        pinned ComfyUI build; node pins apply on first use.
      </p>
      {runtimeMessage ? (
        <p className="mt-2 text-xs text-muted-foreground">{runtimeMessage}</p>
      ) : null}
      {activeJobCount > 0 ? (
        <p className="mt-2 text-xs text-warning-foreground">
          {activeJobCount === 1 ? "1 job is" : `${activeJobCount} jobs are`} in
          the queue. Reinstall waits for the running job, then holds the rest
          until it finishes. Stop pauses the running job, and the rest wait
          until you resume or cancel it.
        </p>
      ) : null}
      <div className="mt-3 flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={runtimeBusy}
          onClick={onInstallComfy}
        >
          Reinstall
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={
            runtimeBusy ||
            !comfy?.installPath ||
            !installed ||
            comfy.status !== "stopped"
          }
          onClick={onStartComfy}
        >
          Start
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={
            runtimeBusy ||
            (comfy?.status !== "running" && comfy?.status !== "starting")
          }
          onClick={onStopComfy}
        >
          Stop
        </Button>
      </div>
    </div>
  )
}
