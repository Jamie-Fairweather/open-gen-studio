import { describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
import type { DownloadJobView } from "@/lib/host"
import { copyDiagnostics } from "@/lib/host-error"
import { DownloadHistoryList } from "./download-history-list"

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

function job(partial: Partial<DownloadJobView>): DownloadJobView {
  return {
    id: "d1",
    spec: { kind: "blueprint", id: "k" },
    title: "T",
    kind: "blueprint",
    status: "done",
    error: null,
    createdAt: 0,
    updatedAt: 1,
    steps: [],
    activeLabel: null,
    downloaded: 0,
    total: null,
    providers: [],
    ...partial,
  }
}

describe("DownloadHistoryList", () => {
  it("returns null when empty", () => {
    const { container } = render(<DownloadHistoryList history={[]} />)
    expect(container.firstChild).toBeNull()
  })

  it("renders status tones and error text", () => {
    render(
      <ul>
        <DownloadHistoryList
          history={[
            job({ id: "1", title: "Ok", status: "done" }),
            job({ id: "2", title: "Bad", status: "error", error: "fail" }),
            job({ id: "3", title: "Stop", status: "cancelled" }),
            job({ id: "4", title: "Hold", status: "paused" }),
          ]}
        />
      </ul>
    )
    expect(screen.getByText("fail")).toBeTruthy()
    // The full error shows without hovering and can be selected to copy.
    expect(screen.getByText("fail").closest(".select-text")).not.toBeNull()
    expect(screen.getByText("fail")).not.toHaveClass("truncate")
    expect(screen.getAllByText("Ready").length).toBeGreaterThan(0)
    expect(screen.getAllByText("Failed").length).toBeGreaterThan(0)
    expect(screen.getAllByText("Cancelled").length).toBeGreaterThan(0)
    expect(screen.getAllByText("Paused").length).toBeGreaterThan(0)
    // Done is green, not the lime kept for actions and selection (DESIGN.md).
    const ready = screen
      .getAllByText("Ready")
      .find((el) => el.classList.contains("font-medium"))!
    expect(ready).toHaveClass("text-success-foreground")
    expect(ready).not.toHaveClass("text-primary")
  })

  it("says a failed download in plain words, with Copy diagnostics", () => {
    const raw =
      "HTTP 401 Unauthorized from https://huggingface.co/black-forest-labs/FLUX.1-dev/resolve/main/flux1-dev.safetensors"
    render(
      <ul>
        <DownloadHistoryList
          history={[
            job({ id: "2", title: "Flux", status: "error", error: raw }),
            job({
              id: "3",
              title: "Stop",
              status: "cancelled",
              error: "cancelled",
            }),
          ]}
        />
      </ul>
    )
    expect(screen.getByText("Download needs permission")).toBeTruthy()
    expect(screen.getByText(/accept its license/)).toBeTruthy()
    // The raw host text only goes to Copy diagnostics.
    expect(screen.queryByText(raw)).toBeNull()
    fireEvent.click(screen.getByRole("button", { name: "Copy diagnostics" }))
    expect(copyDiagnostics).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "network", detail: raw })
    )
    // A cancelled row is not an error: its note shows as it is, with no buttons.
    expect(screen.getByText("cancelled")).toBeTruthy()
    expect(
      screen.getAllByRole("button", { name: "Copy diagnostics" })
    ).toHaveLength(1)
  })
})
