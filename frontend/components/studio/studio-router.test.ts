import { afterEach, describe, expect, it, vi } from "vitest"
import { bindStudioRouter, pushStudioPath } from "./studio-router"

afterEach(() => bindStudioRouter(null))

describe("studio router", () => {
  it("drops a page change until a router is bound", () => {
    expect(() => pushStudioPath("/image")).not.toThrow()
  })

  it("pushes through the bound router, and stops once it is let go", () => {
    const push = vi.fn()
    bindStudioRouter({ push })
    pushStudioPath("/tools")
    expect(push).toHaveBeenCalledWith("/tools")
    bindStudioRouter(null)
    pushStudioPath("/video")
    expect(push).toHaveBeenCalledTimes(1)
  })
})
