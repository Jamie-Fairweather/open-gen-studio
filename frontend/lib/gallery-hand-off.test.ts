import { describe, expect, it, vi } from "vitest"
import { STUDIO_HAND_OFF_ACTIONS, closeAfterHandOff } from "./gallery-hand-off"

describe("closeAfterHandOff", () => {
  it("closes after each action that hands the image to the studio, with its arguments and result", () => {
    const close = vi.fn()
    const onEdit = vi.fn((_item: string, _blueprintId?: string) => "edited")
    const actions = closeAfterHandOff({ onEdit }, close)
    expect(actions.onEdit("item", "bp")).toBe("edited")
    expect(onEdit).toHaveBeenCalledWith("item", "bp")
    expect(close).toHaveBeenCalledTimes(1)
    // The action runs first, so it acts on the gallery's state before it closes.
    expect(onEdit.mock.invocationCallOrder[0]).toBeLessThan(
      close.mock.invocationCallOrder[0]!
    )
  })

  it("wraps every studio hand-off and nothing else", () => {
    const close = vi.fn()
    const all = Object.fromEntries(
      [...STUDIO_HAND_OFF_ACTIONS, "onCopy", "onDelete", "onUpscale"].map(
        (key) => [key, vi.fn()]
      )
    ) as Record<string, () => void>
    const wrapped = closeAfterHandOff(all, close)
    for (const key of ["onCopy", "onDelete", "onUpscale"]) {
      expect(wrapped[key]).toBe(all[key])
    }
    for (const key of STUDIO_HAND_OFF_ACTIONS) {
      close.mockClear()
      wrapped[key]!()
      expect(all[key]).toHaveBeenCalled()
      expect(close, key).toHaveBeenCalledTimes(1)
    }
  })

  it("leaves missing actions missing and other values as they are", () => {
    const actions = closeAfterHandOff(
      { onVary: undefined, title: "Gallery" },
      vi.fn()
    )
    expect(actions.onVary).toBeUndefined()
    expect(actions.title).toBe("Gallery")
  })
})
