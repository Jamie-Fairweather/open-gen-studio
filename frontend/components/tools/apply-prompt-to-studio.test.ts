import { beforeEach, describe, expect, it, vi } from "vitest"

const notifyInfo = vi.hoisted(() => vi.fn())
const notify = vi.hoisted(() => vi.fn())
vi.mock("@/lib/notify", () => ({
  notifyInfo: (...a: Parameters<typeof notifyInfo>) => notifyInfo(...a),
  notify: (...a: Parameters<typeof notify>) => notify(...a),
}))

import {
  applyPromptToStudio,
  USE_IN_STUDIO_TOAST_ID,
} from "./apply-prompt-to-studio"

/** A tiny Image Studio: the prompt and control values the tool writes into. */
function studio(prompt: string, controlValues: Record<string, unknown>) {
  const state = { prompt, controlValues }
  return {
    state,
    setPrompt: vi.fn((p: string) => {
      state.prompt = p
    }),
    setControlValues: vi.fn(
      (
        next:
          | Record<string, unknown>
          | ((p: Record<string, unknown>) => Record<string, unknown>)
      ) => {
        state.controlValues =
          typeof next === "function" ? next(state.controlValues) : next
      }
    ),
  }
}

function send(
  s: ReturnType<typeof studio>,
  prompt: string,
  negative: string | null,
  hasNegativePrompt = true
) {
  const push = vi.fn()
  applyPromptToStudio({
    prompt,
    negative,
    hasNegativePrompt,
    previous: { prompt: s.state.prompt, controlValues: s.state.controlValues },
    setPrompt: s.setPrompt,
    setControlValues: s.setControlValues,
    router: { push },
  })
  return push
}

function undoToast() {
  const toast = notify.mock.calls.at(-1)?.[0] as
    { id: string; action: { label: string; onClick: () => void } } | undefined
  return toast
}

describe("applyPromptToStudio", () => {
  beforeEach(() => {
    notifyInfo.mockReset()
    notify.mockReset()
  })

  it("asks for a prompt when the result is empty", () => {
    const s = studio("old", {})
    send(s, "  ", "n")
    expect(s.setPrompt).not.toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenCalledWith(
      "Prompt required",
      "Enter a prompt first.",
      "generate"
    )
  })

  it("writes the prompt and negative, then opens Image Studio", () => {
    const s = studio("", { seed: 1 })
    const push = send(s, "  hello  ", "bad")
    expect(s.state).toEqual({
      prompt: "hello",
      controlValues: { seed: 1, negative: "bad" },
    })
    expect(push).toHaveBeenCalledWith("/image")
    // Nothing was overwritten, so there is nothing to undo.
    expect(notify).not.toHaveBeenCalled()
  })

  it("leaves the negative alone when the Blueprint takes none", () => {
    const s = studio("", { negative: "keep" })
    send(s, "x", "n", false)
    expect(s.setControlValues).not.toHaveBeenCalled()
    expect(s.state.controlValues).toEqual({ negative: "keep" })
  })

  it("Undo puts back the prompt and negative it replaced", () => {
    const s = studio("my prompt", { seed: 1, negative: "my negative" })
    send(s, "tool prompt", "tool negative")
    expect(s.state).toEqual({
      prompt: "tool prompt",
      controlValues: { seed: 1, negative: "tool negative" },
    })
    const toast = undoToast()!
    expect(toast.id).toBe(USE_IN_STUDIO_TOAST_ID)
    expect(toast.action.label).toBe("Undo")
    toast.action.onClick()
    expect(s.state).toEqual({
      prompt: "my prompt",
      controlValues: { seed: 1, negative: "my negative" },
    })
  })

  it("Undo drops a negative that was not there before", () => {
    const s = studio("my prompt", { seed: 1 })
    send(s, "tool prompt", "tool negative")
    undoToast()!.action.onClick()
    expect(s.state).toEqual({ prompt: "my prompt", controlValues: { seed: 1 } })
  })
})
