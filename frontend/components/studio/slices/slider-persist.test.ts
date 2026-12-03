import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

const host = vi.hoisted(() => ({
  isTauri: vi.fn(() => true),
  setSetting: vi.fn(async (_key: string, _value: string) => {}),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

import { blueprintSession } from "@/lib/blueprint-session/state"
import { createTestStudioStore } from "@/test/create-test-store"
import { bindSessionPersist, SETTING_STUDIO_SESSION } from "./session-persist"

function sessionWrites() {
  return host.setSetting.mock.calls.filter(
    ([key]) => key === SETTING_STUDIO_SESSION
  )
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.useFakeTimers()
  blueprintSession.suppressImagePersist = false
  blueprintSession.pendingSession = null
})

afterEach(() => {
  vi.useRealTimers()
  blueprintSession.suppressImagePersist = true
})

describe("slider drags", () => {
  it("write the session at most once per debounce window", () => {
    const store = createTestStudioStore()
    store.getState().setSessionLoaded(true)
    bindSessionPersist(() => store.getState())
    const s = store.getState()

    // Size, LoRA strength and USDU sliders, many ticks each.
    for (let side = 512; side <= 1536; side += 64) s.applySize("1:1", side)
    for (let i = 0; i < 10; i++) {
      s.setLoraStack([{ id: "l1", strength: i / 10 }])
      s.setUsduSteps(4 + i)
      s.setUsduDenoise(0.1 + i / 100)
    }
    expect(sessionWrites()).toHaveLength(0)

    vi.advanceTimersByTime(400)
    expect(sessionWrites()).toHaveLength(1)
    const written = JSON.parse(String(sessionWrites()[0]?.[1]))
    expect(written).toMatchObject({
      sideLength: 1536,
      usduSteps: 13,
      loraStack: [{ id: "l1", strength: 0.9 }],
    })
  })
})
