import { vi } from "vitest"
import { errorText, explainError } from "@/lib/explain-error"
import type { HostErrorToastOptions } from "@/lib/host-error"

/**
 * `@/lib/host-error` mock for `vi.mock`. `notifyHostError` records the call and returns
 * the real explanation, so callers that show its `message` keep working.
 */
export function createHostErrorMock() {
  return {
    HOST_ERROR_TIMEOUT_MS: 12_000,
    notifyHostError: vi.fn(
      (error: unknown, title?: string, _options?: HostErrorToastOptions) =>
        explainError(error, title)
    ),
    errorActions: vi.fn(() => []),
    copyDiagnostics: vi.fn(async () => {}),
    openLogs: vi.fn(async () => {}),
    diagnosticsText: vi.fn(() => ""),
  }
}

/**
 * Matches whatever was thrown or emitted whose text is `text`: an `Error` with that message,
 * or the string itself. For `notifyHostError` calls, which get the raw error, e.g.
 * `expect(notifyHostError).toHaveBeenCalledWith(withErrorText("disk full"), "Couldn't save")`.
 */
export function withErrorText(text: string) {
  return {
    asymmetricMatch: (actual: unknown) => errorText(actual) === text,
    toString: () => `withErrorText(${JSON.stringify(text)})`,
    toAsymmetricMatcher: () => `withErrorText(${JSON.stringify(text)})`,
  }
}
