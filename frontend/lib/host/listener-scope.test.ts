import { describe, expect, it, vi } from "vitest"
import { createListenerScope } from "./listener-scope"

/** A `listen` call that resolves when the test says so. */
function pendingListen() {
  const unlisten = vi.fn()
  let resolve!: (u: () => void) => void
  const promise = new Promise<() => void>((r) => {
    resolve = r
  })
  return { unlisten, promise, register: () => resolve(unlisten) }
}

describe("createListenerScope", () => {
  it("stops registered listeners on dispose", async () => {
    const scope = createListenerScope()
    const a = pendingListen()
    scope.add(a.promise)
    a.register()
    await a.promise
    expect(a.unlisten).not.toHaveBeenCalled()

    scope.dispose()
    expect(a.unlisten).toHaveBeenCalledTimes(1)
    // Disposing twice never stops a listener twice.
    scope.dispose()
    expect(a.unlisten).toHaveBeenCalledTimes(1)
  })

  it("stops a listener that finishes registering after dispose", async () => {
    // StrictMode / hot reload: React's sync cleanup runs before `listen` resolves.
    const scope = createListenerScope()
    const late = pendingListen()
    scope.add(late.promise)
    scope.dispose()
    expect(late.unlisten).not.toHaveBeenCalled()

    late.register()
    await late.promise
    await Promise.resolve()
    expect(late.unlisten).toHaveBeenCalledTimes(1)
  })

  it("ignores a registration that fails", async () => {
    const scope = createListenerScope()
    const failed = Promise.reject(new Error("no host"))
    scope.add(failed)
    await expect(failed).rejects.toThrow("no host")
    expect(() => scope.dispose()).not.toThrow()
  })
})
