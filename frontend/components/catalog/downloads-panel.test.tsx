import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { DownloadJobView, DownloadSnapshot } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import { DownloadsPanel } from "./downloads-panel"

function job(partial: Partial<DownloadJobView> = {}): DownloadJobView {
  return {
    id: "j1",
    spec: { kind: "blueprint", id: "x" },
    title: "BP",
    kind: "blueprint",
    status: "running",
    error: null,
    createdAt: 0,
    updatedAt: 1,
    steps: [
      {
        id: "s",
        idx: 0,
        stepKind: "http",
        label: "File",
        status: "running",
        bytesDone: 1,
        bytesTotal: 10,
        error: null,
        checking: null,
      },
    ],
    activeLabel: null,
    downloaded: 1,
    total: 10,
    providers: [],
    ...partial,
  }
}

describe("DownloadsPanel", () => {
  it("empty state has no blueprint CTA", () => {
    render(
      <DownloadsPanel
        snapshot={{ active: null, paused: [], queued: [], history: [] }}
        onPause={() => {}}
        onResume={() => {}}
        onCancel={() => {}}
        banner={<p>Notice</p>}
      />
    )
    expect(screen.getByText("Nothing in the queue")).toBeTruthy()
    expect(screen.getByText("Idle")).toBeTruthy()
    expect(screen.queryByRole("button", { name: /Blueprints/i })).toBeNull()
    expect(
      screen.queryByRole("button", { name: /Choose a blueprint/i })
    ).toBeNull()
  })

  it("has no axe violations with a job running and one queued", async () => {
    render(
      <DownloadsPanel
        snapshot={{
          active: job(),
          paused: [],
          queued: [job({ id: "j2", title: "Next", status: "queued" })],
          history: [],
        }}
        onPause={() => {}}
        onResume={() => {}}
        onCancel={() => {}}
      />
    )
    await expectNoAxeViolations()
  })

  it("status lines for active/queued/history combinations", () => {
    const snap = (s: Partial<DownloadSnapshot>): DownloadSnapshot => ({
      active: null,
      paused: [],
      queued: [],
      history: [],
      ...s,
    })
    const handlers = {
      onPause: vi.fn(),
      onResume: vi.fn(),
      onCancel: vi.fn(),
    }

    const { rerender } = render(
      <DownloadsPanel snapshot={snap({ active: job() })} {...handlers} />
    )
    expect(screen.getByText("Transferring")).toBeTruthy()

    rerender(
      <DownloadsPanel
        snapshot={snap({
          active: job(),
          paused: [job({ id: "p1", status: "paused" })],
          queued: [job({ id: "q1", status: "queued" })],
        })}
        {...handlers}
      />
    )
    expect(screen.getByText("Transferring · 1 waiting · 1 paused")).toBeTruthy()

    rerender(
      <DownloadsPanel
        snapshot={snap({
          paused: [
            job({ id: "p1", status: "paused" }),
            job({ id: "p2", status: "paused" }),
          ],
        })}
        {...handlers}
      />
    )
    expect(screen.getByText("2 paused")).toBeTruthy()

    rerender(
      <DownloadsPanel
        snapshot={snap({
          active: job({
            steps: [
              {
                id: "e",
                idx: 0,
                stepKind: "action",
                label: "Extract",
                status: "running",
                bytesDone: 0,
                bytesTotal: null,
                error: null,
                checking: null,
              },
            ],
            total: null,
          }),
          queued: [job({ id: "q1" })],
        })}
        activeDetail="Unpacking"
        {...handlers}
      />
    )
    expect(screen.getByText(/Unpacking · 1 waiting/)).toBeTruthy()

    rerender(
      <DownloadsPanel
        snapshot={snap({ queued: [job({ id: "q1", status: "queued" })] })}
        {...handlers}
      />
    )
    expect(screen.getByText("1 waiting")).toBeTruthy()

    rerender(
      <DownloadsPanel
        snapshot={snap({ history: [job({ id: "h1", status: "done" })] })}
        {...handlers}
      />
    )
    expect(screen.getByText("1 recent")).toBeTruthy()

    rerender(
      <DownloadsPanel snapshot={snap({ active: job() })} {...handlers} />
    )
    rerender(
      <DownloadsPanel
        snapshot={snap({
          active: job({
            status: "running",
            steps: [
              {
                id: "s",
                idx: 0,
                stepKind: "http",
                label: "File",
                status: "running",
                bytesDone: 1,
                bytesTotal: 10,
                error: null,
                checking: null,
              },
            ],
          }),
        })}
        {...handlers}
      />
    )
    expect(screen.getByText("Transferring")).toBeTruthy()

    // INSTALL-22: no bytes for a while reads as stalled, with no frozen speed or ETA.
    rerender(
      <DownloadsPanel
        snapshot={snap({ active: job() })}
        speedBps={5 * 1024 * 1024}
        stalled
        {...handlers}
      />
    )
    expect(screen.getByText("Stalled")).toBeTruthy()
    expect(screen.getByText(/stalled, waiting for data/)).toBeTruthy()
    expect(screen.queryByText(/ETA/)).toBeNull()

    rerender(
      <DownloadsPanel
        snapshot={snap({
          active: job({
            steps: [
              {
                id: "e",
                idx: 0,
                stepKind: "action",
                label: "Extract",
                status: "running",
                bytesDone: 0,
                bytesTotal: null,
                error: null,
                checking: null,
              },
            ],
            total: null,
          }),
        })}
        {...handlers}
      />
    )
    expect(screen.getAllByText(/Extract…/).length).toBeGreaterThan(0)
  })

  it("says Checking, not Stalled, while a finished download is checked", () => {
    const base = job()
    const checking = job({
      downloaded: 10,
      steps: [
        {
          ...base.steps[0]!,
          bytesDone: 10,
          checking: { file: "File", checked: 5, size: 10 },
        },
        { ...base.steps[0]!, id: "next", label: "Next", status: "queued" },
      ],
    })
    render(
      <DownloadsPanel
        snapshot={{ active: checking, paused: [], queued: [], history: [] }}
        stalled
        onPause={() => {}}
        onResume={() => {}}
        onCancel={() => {}}
      />
    )
    expect(screen.getByText("Checking")).toBeTruthy()
    expect(screen.queryByText(/Stalled/)).toBeNull()
    expect(screen.getByText(/Checking… 50%/)).toBeTruthy()
  })

  it("keeps every paused job visible next to the running one (DL-4)", async () => {
    const user = userEvent.setup()
    const handlers = {
      onPause: vi.fn(),
      onResume: vi.fn(),
      onCancel: vi.fn(),
    }
    render(
      <DownloadsPanel
        snapshot={{
          // A was paused, so B started; C was paused before it ran.
          active: job({ id: "b", title: "Bravo" }),
          paused: [
            job({ id: "a", title: "Alpha", status: "paused" }),
            job({ id: "c", title: "Charlie", status: "paused" }),
          ],
          queued: [job({ id: "d", title: "Delta", status: "queued" })],
          history: [],
        }}
        {...handlers}
      />
    )
    for (const title of ["Bravo", "Alpha", "Charlie", "Delta"]) {
      expect(screen.getByText(new RegExp(title))).toBeTruthy()
    }
    // B's own controls show, and each paused job can be resumed.
    await user.click(screen.getByRole("button", { name: /Pause/ }))
    expect(handlers.onPause).toHaveBeenCalledWith("b")
    const resumes = screen.getAllByRole("button", { name: /Resume/ })
    expect(resumes).toHaveLength(2)
    await user.click(resumes[1]!)
    expect(handlers.onResume).toHaveBeenCalledWith("c")
  })

  it("offers Retry on failed and cancelled history rows, and Clear finished", async () => {
    const user = userEvent.setup()
    const onRetry = vi.fn()
    const onClearHistory = vi.fn()
    const failed = job({ id: "f", title: "Flux", status: "error", error: "x" })
    render(
      <DownloadsPanel
        snapshot={{
          active: null,
          paused: [],
          queued: [],
          history: [
            job({ id: "ok", title: "Done one", status: "done" }),
            failed,
            job({ id: "c", title: "Stopped", status: "cancelled" }),
          ],
        }}
        onPause={vi.fn()}
        onResume={vi.fn()}
        onCancel={vi.fn()}
        onRetry={onRetry}
        onClearHistory={onClearHistory}
      />
    )
    expect(screen.queryByRole("button", { name: "Retry Done one" })).toBeNull()
    expect(screen.getByRole("button", { name: "Retry Stopped" })).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Retry Flux" }))
    expect(onRetry).toHaveBeenCalledWith(failed)
    await user.click(screen.getByRole("button", { name: "Clear finished" }))
    expect(onClearHistory).toHaveBeenCalled()
  })
})
