import type { CatalogGatePatch, GateNeed, PendingInstall } from "./types"

/** Store write that closes every gate dialog and forgets the row that was waiting. */
export const CLOSED_INSTALL_GATE: CatalogGatePatch = {
  pendingInstall: null,
  hfTokenDialogOpen: false,
  civitaiTokenDialogOpen: false,
  gatedModelDialogOpen: false,
  gatedModelRepos: [],
}

/**
 * Open the dialog `need` asks for and make `pending` the one row waiting on it. The other
 * gate dialogs close, so an older pending row can never be resumed by a later confirm.
 */
export function catalogGatePatch(
  need: GateNeed,
  pending: PendingInstall
): CatalogGatePatch {
  const patch: CatalogGatePatch = {
    ...CLOSED_INSTALL_GATE,
    pendingInstall: pending,
  }
  switch (need.type) {
    case "hf-token":
      return { ...patch, hfTokenDialogOpen: true }
    case "civitai-token":
      return { ...patch, civitaiTokenDialogOpen: true }
    case "gated-terms":
      return {
        ...patch,
        gatedModelRepos: need.repos,
        gatedModelDialogOpen: true,
      }
  }
}
