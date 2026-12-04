import { vi } from "vitest"
import { explainError } from "@/lib/explain-error"

/**
 * `@/lib/host-error` mock for `vi.mock`. `notifyHostError` records the call and returns
 * the real explanation, so callers that show its `message` keep working.
 */
export function createHostErrorMock() {
  return {
    HOST_ERROR_TIMEOUT_MS: 12_000,
    notifyHostError: vi.fn((error: unknown, title?: string, _id?: string) =>
      explainError(error, title)
    ),
    errorActions: vi.fn(() => []),
    copyDiagnostics: vi.fn(async () => {}),
    openLogs: vi.fn(async () => {}),
    diagnosticsText: vi.fn(() => ""),
  }
}
