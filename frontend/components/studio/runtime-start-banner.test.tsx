/** @vitest-environment jsdom */
import { act, cleanup, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { RuntimeInstall } from "@/lib/host"

const host = await vi.hoisted(async () => {
  const { makeRuntimeInstall } = await import("@/test/fixtures")
  return {
    startComfyui: vi.fn(async () => makeRuntimeInstall({ status: "starting" })),
    revealComfyuiLog: vi.fn(async () => "C:/comfy/oga-comfyui.log"),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

const store = vi.hoisted(() => ({
  current: null as ReturnType<
    typeof import("@/test/create-test-store").createTestStudioStore
  > | null,
}))

vi.mock("@/components/studio/store", async () => {
  const { createTestStudioStore } = await import("@/test/create-test-store")
  const { useShallow } = await import("zustand/react/shallow")
  const useStore = createTestStudioStore()
  store.current = useStore
  return {
    useStudioStore: useStore,
    useStudioSelector: <T,>(
      sel: (s: ReturnType<typeof useStore.getState>) => T
    ) => useStore(useShallow(sel)),
  }
})

import { copyDiagnostics, notifyHostError } from "@/lib/host-error"
import { resolveFirstRunComplete } from "@/lib/first-run"
import { canAutoStartComfy } from "./slices/runtime"
import {
  explainStartError,
  RuntimeStartBanner,
  runtimeStartError,
} from "./runtime-start-banner"

const TIMEOUT =
  "ComfyUI did not become healthy on port 8188 in time.\n\nLog (C:/comfy/oga-comfyui.log):\nTraceback…"

function comfy(partial: Partial<RuntimeInstall> = {}): RuntimeInstall {
  return {
    id: "comfy",
    engine: "comfyui",
    version: "v1",
    installPath: "C:/comfy",
    port: 8188,
    installState: "installed",
    status: "stopped",
    error: null,
    lastStartError: null,
    createdAt: 0,
    updatedAt: 0,
    ...partial,
  }
}

beforeEach(() => {
  cleanup()
  vi.clearAllMocks()
  store.current!.setState({
    runtimes: [],
    runtimeBusy: false,
    comfyCrashed: false,
  })
})

describe("RuntimeStartBanner", () => {
  it("start timeout keeps the studio usable and offers Start again", async () => {
    const user = userEvent.setup()
    const s = store.current!
    s.setState({ runtimes: [comfy({ status: "starting" })] })
    render(<RuntimeStartBanner />)
    expect(screen.queryByText("ComfyUI didn't start")).toBeNull()

    // Health wait timed out: backend stops the process and records only a start error.
    act(() => {
      s.getState().setRuntimes([comfy({ lastStartError: TIMEOUT })])
    })
    const runtimes = s.getState().runtimes
    // Even with no saved flag yet, a failed start still counts as set up.
    expect(
      resolveFirstRunComplete({ settings: {}, runtimes, blueprints: [] })
        .complete
    ).toBe(true)
    expect(canAutoStartComfy(runtimes)).toBe(false)

    expect(screen.getByText("ComfyUI didn't start")).toBeInTheDocument()
    expect(
      screen.getByText("ComfyUI did not become healthy on port 8188 in time.")
    ).toBeInTheDocument()

    await user.click(screen.getByRole("button", { name: "Start again" }))
    expect(host.startComfyui).toHaveBeenCalledTimes(1)

    await user.click(screen.getByRole("button", { name: "View log" }))
    expect(host.revealComfyuiLog).toHaveBeenCalledTimes(1)

    // The next start clears the error, so the banner goes away.
    act(() => {
      s.getState().setRuntimes([comfy({ status: "starting" })])
    })
    expect(screen.queryByText("ComfyUI didn't start")).toBeNull()
  })

  it("names a crash after ComfyUI was running, not a failed start", () => {
    const crash =
      "ComfyUI stopped unexpectedly (exit code 0xC0000005).\n\nLog (C:/comfy/oga-comfyui.log):\nSegfault"
    store.current!.setState({
      runtimes: [comfy({ lastStartError: crash })],
      comfyCrashed: true,
    })
    render(<RuntimeStartBanner />)
    expect(screen.getByText("ComfyUI stopped unexpectedly")).toBeInTheDocument()
    expect(screen.queryByText("ComfyUI didn't start")).toBeNull()
    expect(
      screen.getByText("ComfyUI stopped unexpectedly (exit code 0xC0000005).")
    ).toBeInTheDocument()
    // Nothing warms a crashed ComfyUI back into the same crash on its own.
    expect(canAutoStartComfy(store.current!.getState().runtimes)).toBe(false)
    expect(screen.getByRole("button", { name: "Start again" })).toBeEnabled()
  })

  it("reports a missing log instead of failing silently", async () => {
    const user = userEvent.setup()
    host.revealComfyuiLog.mockRejectedValueOnce(new Error("No ComfyUI log yet"))
    store.current!.setState({ runtimes: [comfy({ lastStartError: TIMEOUT })] })
    render(<RuntimeStartBanner />)
    await user.click(screen.getByRole("button", { name: "View log" }))
    await vi.waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        new Error("No ComfyUI log yet"),
        "Couldn't open the ComfyUI log"
      )
    )
  })

  it("says a crash in plain words, read from the log tail, with Copy diagnostics", async () => {
    const user = userEvent.setup()
    const crash =
      "ComfyUI stopped unexpectedly (exit code 1).\n\nLog (C:/comfy/oga-comfyui.log):\ntorch.OutOfMemoryError: CUDA out of memory. Tried to allocate 2.00 GiB"
    store.current!.setState({
      runtimes: [comfy({ lastStartError: crash })],
      comfyCrashed: true,
    })
    render(<RuntimeStartBanner />)
    expect(screen.getByText("ComfyUI stopped unexpectedly")).toBeInTheDocument()
    expect(
      screen.getByText(/needed more video memory than your graphics card/)
    ).toBeInTheDocument()
    expect(screen.queryByText(/torch/)).toBeNull()
    await user.click(screen.getByRole("button", { name: "Copy diagnostics" }))
    expect(copyDiagnostics).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "out-of-memory", detail: crash })
    )
  })

  it("explains a start error from its first line when it is not a known kind", () => {
    const explained = explainStartError(
      "ComfyUI exited during startup (exit code 1).\n\nLog:\nTraceback (most recent call last):\n  File x\nValueError: bad flag",
      "ComfyUI didn't start"
    )
    expect(explained.kind).toBe("unknown")
    expect(explained.title).toBe("ComfyUI didn't start")
    // The reason, not the last line of the log tail.
    expect(explained.message).toBe(
      "ComfyUI exited during startup (exit code 1)."
    )
    expect(explained.detail).toContain("ValueError: bad flag")
  })

  it("stays out of the way of installs", () => {
    expect(runtimeStartError(null)).toBeNull()
    expect(runtimeStartError(comfy())).toBeNull()
    expect(
      runtimeStartError(comfy({ installState: "failed", lastStartError: "x" }))
    ).toBeNull()
    expect(
      runtimeStartError(
        comfy({ installState: "installing", lastStartError: "x" })
      )
    ).toBeNull()
    expect(runtimeStartError(comfy({ lastStartError: "  boom " }))).toBe("boom")
  })
})
