import { onRuntimeProgress, onRuntimesUpdated } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import {
  notify,
  notifySuccess,
  notifyUpdate,
  RUNTIME_TOAST_ID,
} from "@/lib/notify"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/** Bind runtimes-updated and runtime-progress host events; writes runtime status and Comfy health into the store. */
export function registerRuntimeListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  handles.add(
    onRuntimesUpdated((runtime) => {
      getStore().setRuntimes((prev) => {
        const i = prev.findIndex((x) => x.id === runtime.id)
        if (i === -1) return [runtime, ...prev]
        const next = [...prev]
        next[i] = runtime
        return next
      })
      const runtimeJobActive =
        getStore().downloadSnapshot.active?.kind === "runtime"
      getStore().setRuntimeBusy(
        runtime.installState === "installing" ||
          runtime.status === "starting" ||
          runtimeJobActive
      )
      // Starting again (from any caller) ends the crash state the banner shows.
      if (runtime.status !== "stopped") getStore().setComfyCrashed(false)
      if (runtime.status === "running") {
        getStore().setComfyHealthy(true)
        getStore().setRuntimeMessage("Runtime is running")
        getStore().setRuntimeBusy(false)
        notifyUpdate(RUNTIME_TOAST_ID, {
          title: "Runtime ready",
          description: "Running",
          type: "success",
        })
      } else if (runtime.status === "stopped") {
        getStore().setComfyHealthy(false)
        // Failed start: the banner shows it; the toast comes from the start / progress error.
        if (runtime.lastStartError) {
          getStore().setRuntimeMessage("ComfyUI didn't start")
          getStore().setRuntimeBusy(false)
        } else if (!runtimeJobActive && runtime.installState === "installed") {
          getStore().setRuntimeMessage("Runtime ready")
          getStore().setRuntimeBusy(false)
        }
      }
      if (runtime.installState === "failed") {
        getStore().setRuntimeBusy(false)
      }
    })
  )

  handles.add(
    onRuntimeProgress((p) => {
      getStore().setRuntimeMessage(p.message)
      if (p.stage === "done") {
        getStore().setRuntimeBusy(false)
        notifySuccess("Runtime Installed", p.message)
        // Fresh install lands as "installed" + stopped — start it so the studio is warm.
        getStore().maybeAutoStartComfy()
      } else if (p.stage === "ready") {
        getStore().setRuntimeBusy(false)
        getStore().setComfyHealthy(true)
        // Only resolves a visible "Starting runtime" toast; a quiet auto-start stays quiet.
        notifyUpdate(RUNTIME_TOAST_ID, {
          title: "Runtime ready",
          description: p.message,
          type: "success",
        })
      } else if (p.stage === "error") {
        getStore().setRuntimeBusy(false)
        getStore().setComfyHealthy(false)
        // Same id as the spinner, so "Starting runtime" becomes this error instead of sticking.
        notifyHostError(p.message, "Runtime error", RUNTIME_TOAST_ID)
      } else if (p.stage === "warning") {
        // The install goes on, but the user has something to do (e.g. copy back custom
        // nodes from where they were kept): stays until closed.
        notify({
          title: "ComfyUI install needs your attention",
          description: p.message,
          type: "warning",
          timeout: 0,
        })
      } else if (p.stage === "exited") {
        // ComfyUI died on its own after it was running; the message ends with its log tail.
        getStore().setRuntimeBusy(false)
        getStore().setComfyHealthy(false)
        getStore().setComfyCrashed(true)
        getStore().setRuntimeMessage("ComfyUI stopped unexpectedly")
        notifyHostError(
          p.message,
          "ComfyUI stopped unexpectedly",
          RUNTIME_TOAST_ID
        )
      }
      // start / extract / configure / download: message only — the starter owns the
      // spinner (quiet auto-start has none), detail lives on Downloads.
    })
  )
}
