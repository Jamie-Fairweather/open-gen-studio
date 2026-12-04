/** @vitest-environment jsdom */
import { beforeEach, describe, expect, it, vi } from "vitest"
import { act, renderHook } from "@testing-library/react"

const push = vi.fn()
const applyPromptToStudio = vi.fn()

vi.mock("next/navigation", () => ({
  useRouter: () => ({ push }),
}))

vi.mock("@/components/tools/apply-prompt-to-studio", () => ({
  applyPromptToStudio: (...a: Parameters<typeof applyPromptToStudio>) =>
    applyPromptToStudio(...a),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock()
})

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => {
    const actual =
      await importOriginal<
        typeof import("@/components/studio/slices/session-persist")
      >()
    return { ...actual, bindSessionPersist: vi.fn() }
  }
)

import { useStudioStore } from "@/components/studio/store"
import { makeBlueprint, makeBlueprintDetail } from "@/test/fixtures"
import { useToolStudioBridge } from "./use-tool-studio-bridge"

describe("useToolStudioBridge", () => {
  beforeEach(() => {
    applyPromptToStudio.mockReset()
    push.mockReset()
    useStudioStore.setState({
      prompt: "",
      controlValues: {},
      detail: null,
      selectedId: null,
      blueprints: [],
    })
  })

  it("sendToStudio forwards to applyPromptToStudio with what Studio holds now", () => {
    useStudioStore.setState({ prompt: "mine", controlValues: { seed: 3 } })
    const { result } = renderHook(() => useToolStudioBridge())
    act(() => {
      result.current.sendToStudio("hello", "neg")
    })
    expect(applyPromptToStudio).toHaveBeenCalledWith(
      expect.objectContaining({
        prompt: "hello",
        negative: "neg",
        previous: { prompt: "mine", controlValues: { seed: 3 } },
        router: { push },
      })
    )
  })

  it("on /tools, sees the active Image Blueprint's negative control", () => {
    useStudioStore.setState({
      studioTab: "tools",
      blueprints: [makeBlueprint({ id: "img", category: "image" })],
      selectedId: "img",
      detail: makeBlueprintDetail({
        id: "img",
        arch: "sdxl",
        capabilities: { negative: true },
      }),
      controlValues: { cfg: 6 },
    })
    const { result } = renderHook(() => useToolStudioBridge())
    expect(result.current.hasNegativePrompt).toBe(true)
  })
})
