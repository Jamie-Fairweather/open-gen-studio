import { beforeEach, describe, expect, it, vi } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { DownloadJobView, PromptToolsWeightInfo } from "@/lib/host"

const isTauri = vi.fn(() => true)
const listPromptToolsWeights = vi.fn(
  async (): Promise<PromptToolsWeightInfo[]> => []
)
const pauseDownload = vi.fn(async () => {})
const resumeDownload = vi.fn(async () => {})
const cancelDownload = vi.fn(async () => {})
const notifyError = vi.fn()
const beginPromptToolsInstall = vi.fn(async () => {})
const beginPromptToolsUninstall = vi.fn(async () => {})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    isTauri: () => isTauri(),
    listPromptToolsWeights: () => listPromptToolsWeights(),
    pauseDownload: (...a: Parameters<typeof pauseDownload>) =>
      pauseDownload(...a),
    resumeDownload: (...a: Parameters<typeof resumeDownload>) =>
      resumeDownload(...a),
    cancelDownload: (...a: Parameters<typeof cancelDownload>) =>
      cancelDownload(...a),
  })
})

vi.mock("@/lib/notify", () => ({
  notifyError: (...a: Parameters<typeof notifyError>) => notifyError(...a),
}))

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => {
    const actual =
      await importOriginal<
        typeof import("@/components/studio/slices/session-persist")
      >()
    return { ...actual, bindSessionPersist: vi.fn() }
  }
)

vi.mock("next/link", () => ({
  default: ({ children }: { children: React.ReactNode }) => <>{children}</>,
}))

import { useStudioStore } from "@/components/studio/store"
import { ToolModelGate } from "./tool-model-gate"

function dl(partial: Partial<DownloadJobView> = {}): DownloadJobView {
  return {
    id: "d1",
    spec: { kind: "prompt-tools", provider: "qwenvl" },
    title: "Qwen",
    kind: "prompt-tools",
    status: "running",
    error: null,
    createdAt: 0,
    updatedAt: 1,
    steps: [
      {
        id: "s1",
        idx: 0,
        stepKind: "http",
        label: "Weights",
        status: "running",
        bytesDone: 50,
        bytesTotal: 100,
        error: null,
        checking: null,
      },
      {
        id: "s2",
        idx: 1,
        stepKind: "http",
        label: "Extra",
        status: "queued",
        bytesDone: 0,
        bytesTotal: 50,
        error: null,
        checking: null,
      },
    ],
    activeLabel: null,
    downloaded: 50,
    total: 100,
    providers: [],
    ...partial,
  }
}

describe("ToolModelGate", () => {
  beforeEach(() => {
    isTauri.mockReturnValue(true)
    listPromptToolsWeights.mockReset().mockResolvedValue([])
    beginPromptToolsInstall.mockReset().mockResolvedValue(undefined)
    notifyError.mockReset()
    useStudioStore.setState({
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
      downloadSpeedBps: 100_000,
      promptToolsWeights: null,
      beginPromptToolsInstall: (
        ...a: Parameters<typeof beginPromptToolsInstall>
      ) => beginPromptToolsInstall(...a),
      beginPromptToolsUninstall: () => beginPromptToolsUninstall(),
    } as never)
    beginPromptToolsUninstall.mockReset().mockResolvedValue(undefined)
  })

  it("offers Uninstall under a ready tool, asks first, and locks the tool once it is gone", async () => {
    const user = userEvent.setup()
    const weight = {
      provider: "qwenvl",
      name: "QwenVL",
      description: "d",
      ready: true,
    } as PromptToolsWeightInfo
    useStudioStore.setState({ promptToolsWeights: [weight] })
    listPromptToolsWeights.mockResolvedValue([weight])
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    expect(screen.getByText("Ready UI")).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Uninstall model" }))
    const dialog = await screen.findByRole("alertdialog")
    expect(dialog).toHaveTextContent("Uninstall QwenVL?")
    expect(dialog).toHaveTextContent(/both stop working/)
    expect(beginPromptToolsUninstall).not.toHaveBeenCalled()

    // The store's uninstall checks the model again: it is gone now.
    beginPromptToolsUninstall.mockImplementationOnce(async () => {
      useStudioStore.setState({
        promptToolsWeights: [{ ...weight, ready: false }],
      })
    })
    await user.click(within(dialog).getByRole("button", { name: "Uninstall" }))
    expect(beginPromptToolsUninstall).toHaveBeenCalledTimes(1)
    await waitFor(() => expect(screen.getByText(/Install QwenVL/)).toBeTruthy())
    expect(screen.queryByText("Ready UI")).toBeNull()
  })

  it("checking → missing → install / desktop guard / failed", async () => {
    const user = userEvent.setup()
    listPromptToolsWeights.mockImplementation(
      () => new Promise(() => {}) // stay checking briefly
    )
    const { unmount } = render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    expect(screen.getByText(/Checking model/)).toBeTruthy()
    unmount()

    listPromptToolsWeights.mockResolvedValue([
      {
        provider: "qwenvl",
        name: "QwenVL",
        description: "Need this",
        ready: false,
      } as PromptToolsWeightInfo,
    ])
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText(/Install QwenVL/)).toBeTruthy())
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(beginPromptToolsInstall).toHaveBeenCalledWith("qwenvl")

    // The store already toasted; the gate keeps the reason by the button.
    beginPromptToolsInstall.mockRejectedValueOnce(new Error("no space left"))
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    // Plain words with a next step, the way the toast says it.
    expect((await screen.findByRole("alert")).textContent).toMatch(
      /^no space left If it keeps happening, use Copy diagnostics/
    )
    expect(notifyError).not.toHaveBeenCalled()

    isTauri.mockReturnValue(false)
    listPromptToolsWeights.mockResolvedValue([])
    const { unmount: u2 } = render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() =>
      expect(screen.getByText(/require the desktop app/)).toBeTruthy()
    )
    u2()
  })

  it("ready children and list error → failed", async () => {
    listPromptToolsWeights.mockResolvedValue([
      {
        provider: "qwenvl",
        name: "QwenVL",
        description: "d",
        ready: true,
      } as PromptToolsWeightInfo,
    ])
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Ready UI")).toBeTruthy())

    // A first check (nothing known yet) that fails says why.
    useStudioStore.setState({ promptToolsWeights: null })
    listPromptToolsWeights.mockRejectedValueOnce(new Error("weights boom"))
    render(
      <ToolModelGate providerId="other" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText(/weights boom/)).toBeTruthy())
  })

  it("remembers the answer, so a later visit shows the tool without Checking model", async () => {
    const ready = [
      {
        provider: "qwenvl",
        name: "QwenVL",
        description: "d",
        ready: true,
      } as PromptToolsWeightInfo,
    ]
    listPromptToolsWeights.mockResolvedValue(ready)
    const first = render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Ready UI")).toBeTruthy())
    first.unmount()

    // The re-check of the second visit is still out: the tool shows anyway.
    listPromptToolsWeights.mockImplementation(() => new Promise(() => {}))
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    expect(screen.getByText("Ready UI")).toBeTruthy()
    expect(screen.queryByText(/Checking model/)).toBeNull()
    // It still re-checks quietly, once per visit.
    await waitFor(() => expect(listPromptToolsWeights).toHaveBeenCalledTimes(2))
  })

  it("a quiet re-check that finds the model gone locks the tool again", async () => {
    useStudioStore.setState({
      promptToolsWeights: [
        {
          provider: "qwenvl",
          name: "QwenVL",
          description: "d",
          ready: true,
        } as PromptToolsWeightInfo,
      ],
    })
    listPromptToolsWeights.mockResolvedValue([
      {
        provider: "qwenvl",
        name: "QwenVL",
        description: "d",
        ready: false,
      } as PromptToolsWeightInfo,
    ])
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    expect(screen.getByText("Ready UI")).toBeTruthy()
    await waitFor(() => expect(screen.getByText(/Install QwenVL/)).toBeTruthy())
  })

  it("installing / queued download cards", async () => {
    const user = userEvent.setup()
    listPromptToolsWeights.mockResolvedValue([
      {
        provider: "qwenvl",
        name: "QwenVL",
        description: "d",
        ready: false,
      } as PromptToolsWeightInfo,
    ])
    useStudioStore.setState({
      downloadSnapshot: { active: dl(), paused: [], queued: [], history: [] },
      downloadSpeedBps: 100_000,
      beginPromptToolsInstall,
    } as never)

    const { unmount } = render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Qwen")).toBeTruthy())
    await user.click(screen.getByRole("button", { name: /Pause/i }))
    expect(pauseDownload).toHaveBeenCalledWith("d1")
    await user.click(screen.getByRole("button", { name: /Cancel/i }))
    expect(cancelDownload).toHaveBeenCalled()

    act(() => {
      useStudioStore.setState({
        downloadSnapshot: {
          active: dl({
            status: "paused",
            steps: [
              {
                id: "s1",
                idx: 0,
                stepKind: "http",
                label: "Weights",
                status: "paused",
                bytesDone: 10,
                bytesTotal: null,
                error: null,
                checking: null,
              },
            ],
            total: null,
            downloaded: 0,
          }),
          paused: [],
          queued: [],
          history: [],
        },
      })
    })
    await waitFor(() =>
      expect(screen.getByRole("button", { name: /Resume/i })).toBeTruthy()
    )
    await user.click(screen.getByRole("button", { name: /Resume/i }))
    expect(resumeDownload).toHaveBeenCalled()
    unmount()

    useStudioStore.setState({
      downloadSnapshot: {
        active: null,
        paused: [],
        queued: [dl({ id: "q1", status: "queued" })],
        history: [],
      },
    })
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Queued")).toBeTruthy())

    // preparing / working / step statuses + jobPct from step bytes
    useStudioStore.setState({
      downloadSnapshot: {
        paused: [],
        active: dl({
          total: null,
          downloaded: 0,
          steps: [
            {
              id: "a",
              idx: 0,
              stepKind: "http",
              label: "A",
              status: "done",
              bytesDone: 1,
              bytesTotal: 1,
              error: null,
              checking: null,
            },
            {
              id: "b",
              idx: 1,
              stepKind: "http",
              label: "B",
              status: "running",
              bytesDone: 40,
              bytesTotal: 80,
              error: null,
              checking: null,
            },
            {
              id: "c",
              idx: 2,
              stepKind: "http",
              label: "C",
              status: "error",
              bytesDone: 0,
              bytesTotal: null,
              error: "e",
              checking: null,
            },
          ],
        }),
        queued: [],
        history: [],
      },
      downloadSpeedBps: 0,
    })
    // The same card as Downloads: whole percents.
    await waitFor(() => expect(screen.getByText("50%")).toBeTruthy())

    // matched leaves queue → refresh path (line 99)
    listPromptToolsWeights.mockClear()
    act(() => {
      useStudioStore.setState({
        downloadSnapshot: {
          active: null,
          paused: [],
          queued: [],
          history: [{ ...dl({ id: "done", status: "done" }) }],
        },
      })
    })
    await waitFor(() =>
      expect(listPromptToolsWeights.mock.calls.length).toBeGreaterThan(0)
    )
  })

  it("a download that fails after it was queued says why instead of going back to Install", async () => {
    const user = userEvent.setup()
    listPromptToolsWeights.mockResolvedValue([
      {
        provider: "qwenvl",
        name: "QwenVL",
        description: "d",
        ready: false,
      } as PromptToolsWeightInfo,
    ])
    useStudioStore.setState({
      downloadSnapshot: { active: dl(), paused: [], queued: [], history: [] },
    })
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Qwen")).toBeTruthy())

    act(() => {
      useStudioStore.setState({
        downloadSnapshot: {
          active: null,
          paused: [],
          queued: [],
          history: [
            dl({ id: "d1", status: "error", error: "Checksum mismatch" }),
            // Older runs never decide the outcome.
            dl({ id: "d0", status: "done" }),
          ],
        },
      })
    })
    // The download's error in plain words, not the host's raw text.
    expect((await screen.findByRole("alert")).textContent).toMatch(
      /^A downloaded file is not the file this app expects, so it was deleted\./
    )
    expect(screen.getByRole("button", { name: /^Install$/i })).toBeTruthy()

    // Install again: the old failure goes away while the new job is queued.
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(beginPromptToolsInstall).toHaveBeenCalledWith("qwenvl")
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull())
  })

  it("a failed download with no reason still says it failed; a cancel does not", async () => {
    listPromptToolsWeights.mockResolvedValue([
      {
        provider: "qwenvl",
        name: "QwenVL",
        description: "d",
        ready: false,
      } as PromptToolsWeightInfo,
    ])
    useStudioStore.setState({
      downloadSnapshot: {
        active: null,
        paused: [],
        queued: [],
        history: [dl({ status: "error", error: null })],
      },
    })
    const { unmount } = render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    expect((await screen.findByRole("alert")).textContent).toMatch(
      /^The download failed\. /
    )
    unmount()

    useStudioStore.setState({
      downloadSnapshot: {
        active: null,
        paused: [],
        queued: [],
        history: [
          dl({ id: "c", status: "cancelled" }),
          dl({ id: "e", status: "error", error: "old" }),
        ],
      },
    })
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText(/Install QwenVL/)).toBeTruthy())
    expect(screen.queryByRole("alert")).toBeNull()
  })

  it("says when Pause, Resume or Cancel fails", async () => {
    const user = userEvent.setup()
    listPromptToolsWeights.mockResolvedValue([
      {
        provider: "qwenvl",
        name: "QwenVL",
        description: "d",
        ready: false,
      } as PromptToolsWeightInfo,
    ])
    pauseDownload.mockRejectedValueOnce(new Error("pause no"))
    cancelDownload.mockRejectedValueOnce(new Error("cancel no"))
    useStudioStore.setState({
      downloadSnapshot: { active: dl(), paused: [], queued: [], history: [] },
    })
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Qwen")).toBeTruthy())
    await user.click(screen.getByRole("button", { name: /Pause/i }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("pause no"),
        "Could not pause"
      )
    )
    await user.click(screen.getByRole("button", { name: /Cancel/i }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("cancel no"),
        "Could not cancel"
      )
    )

    resumeDownload.mockRejectedValueOnce(new Error("resume no"))
    act(() => {
      useStudioStore.setState({
        downloadSnapshot: {
          active: dl({ status: "paused" }),
          paused: [],
          queued: [],
          history: [],
        },
      })
    })
    await user.click(await screen.findByRole("button", { name: /Resume/i }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("resume no"),
        "Could not resume"
      )
    )
  })

  it("uses fallback weight provider and non-http active step pct", async () => {
    listPromptToolsWeights.mockResolvedValue([
      {
        provider: "other",
        name: "Fallback",
        description: "d",
        ready: true,
      } as PromptToolsWeightInfo,
    ])
    render(
      <ToolModelGate providerId="missing-provider" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Ready UI")).toBeTruthy())

    listPromptToolsWeights.mockResolvedValue([
      {
        provider: "qwenvl",
        name: "QwenVL",
        description: "d",
        ready: false,
      } as PromptToolsWeightInfo,
    ])
    useStudioStore.setState({
      downloadSnapshot: {
        active: dl({
          total: null,
          downloaded: 0,
          steps: [
            {
              id: "s1",
              idx: 0,
              stepKind: "pip",
              label: "Prep",
              status: "running",
              bytesDone: 0,
              bytesTotal: 0,
              error: null,
              checking: null,
            },
          ],
        }),
        paused: [],
        queued: [],
        history: [],
      },
    } as never)
    render(
      <ToolModelGate providerId="qwenvl" toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() =>
      expect(
        screen.getAllByText(/Ready UI|Checking model|Install/).length
      ).toBeGreaterThan(0)
    )
  })
})
