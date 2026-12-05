"use client"

import { useShallow } from "zustand/react/shallow"
import {
  CivitaiTokenDialog,
  GatedModelDialog,
  HfTokenDialog,
} from "@/components/dialogs"
import { useStudioStore } from "@/components/studio/store"
import type { DialogPortalContainer } from "@/components/ui/dialog"

/**
 * The store-wired install gates: the Hugging Face token, CivitAI key and gated-terms
 * dialogs for the install waiting in `pendingInstall`. Mount it once at a time: under the
 * studio chrome normally, inside the setup cover (`container`) while setup is up.
 */
export function InstallGateDialogs({
  container,
}: {
  /** Portal the dialogs into this element instead of the body. */
  container?: DialogPortalContainer
}) {
  const gate = useStudioStore(
    useShallow((s) => ({
      gatedOpen: s.gatedModelDialogOpen,
      gatedRepos: s.gatedModelRepos,
      handleGatedConfirm: s.handleGatedModelDialogConfirm,
      hfOpen: s.hfTokenDialogOpen,
      civitaiOpen: s.civitaiTokenDialogOpen,
      pendingInstall: s.pendingInstall,
      dismissGate: s.dismissInstallGate,
      blueprints: s.blueprints,
      controlModels: s.controlModelsCatalog,
      loraPacks: s.loraPacks,
      handleHfConfirm: s.handleHfTokenDialogConfirm,
      handleCivitaiConfirm: s.handleCivitaiTokenDialogConfirm,
    }))
  )
  const pending = gate.pendingInstall
  const pendingName = !pending
    ? null
    : pending.kind === "blueprint"
      ? (gate.blueprints.find((b) => b.id === pending.id)?.name ?? null)
      : pending.kind === "control-model"
        ? (gate.controlModels?.find((m) => m.id === pending.id)?.name ?? null)
        : (gate.loraPacks.find((p) => p.id === pending.id)?.name ?? null)
  // Closing a gate dialog (Cancel, Esc, ×) drops the waiting install; confirms close the
  // dialogs from the store instead, so they never come through here.
  const onGateOpenChange = (open: boolean) => {
    if (!open) gate.dismissGate()
  }

  // Each gate dialog starts a fresh draft per opening (its content mounts per opening),
  // so a new gate never shows an old one, and closing keeps its animation.
  return (
    <>
      <GatedModelDialog
        open={gate.gatedOpen}
        onOpenChange={onGateOpenChange}
        blueprintName={pendingName}
        repos={gate.gatedRepos}
        onConfirm={gate.handleGatedConfirm}
        container={container}
      />

      <HfTokenDialog
        open={gate.hfOpen}
        onOpenChange={onGateOpenChange}
        blueprintName={pendingName}
        onConfirm={gate.handleHfConfirm}
        container={container}
      />

      <CivitaiTokenDialog
        open={gate.civitaiOpen}
        onOpenChange={onGateOpenChange}
        blueprintName={pendingName}
        onConfirm={gate.handleCivitaiConfirm}
        container={container}
      />
    </>
  )
}
