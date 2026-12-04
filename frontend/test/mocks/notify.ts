import { vi } from "vitest"

export function createNotifyMock() {
  return {
    RUNTIME_TOAST_ID: "runtime",
    notify: vi.fn(),
    notifyError: vi.fn(),
    notifySuccess: vi.fn(),
    notifyWarning: vi.fn(),
    notifyInfo: vi.fn(),
    notifyProgress: vi.fn(),
    notifyUpdate: vi.fn(),
    notifyDismiss: vi.fn(),
  }
}
