import { beforeEach, describe, expect, it, vi } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type {
  DownloadJobView,
  PromptToolsModelId,
  PromptToolsModels,
} from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import { makePromptToolsModels } from "@/test/fixtures"

const isTauri = vi.fn(() => true)
const listPromptToolsModels = vi.fn(async (): Promise<PromptToolsModels> =>
  makePromptToolsModels()
)

/** Neither model installed; Install gets the 4B, named "Qwen3.5 4B". */
const missing = () => makePromptToolsModels()
/** The 4B installed and active. */
const installed = () => makePromptToolsModels({ installed: ["qwen3.5-4b"] })
const setPromptToolsModel = vi.fn(async (_model: PromptToolsModelId) => {})
const pauseDownload = vi.fn(async () => {})
const resumeDownload = vi.fn(async () => {})
const cancelDownload = vi.fn(async () => {})
const notifyError = vi.fn()
const beginPromptToolsInstall = vi.fn(async (_model: string) => {})
const beginPromptToolsUninstall = vi.fn(async (_model: string) => {})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    isTauri: () => isTauri(),
    listPromptToolsModels: () => listPromptToolsModels(),
    setPromptToolsModel: (...a: Parameters<typeof setPromptToolsModel>) =>
      setPromptToolsModel(...a),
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
    spec: { kind: "prompt-tools", provider: "qwen3.5-4b" },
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
    listPromptToolsModels.mockReset().mockResolvedValue(missing())
    beginPromptToolsInstall.mockReset().mockResolvedValue(undefined)
    notifyError.mockReset()
    useStudioStore.setState({
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
      downloadSpeedBps: 100_000,
      promptToolsModels: null,
      beginPromptToolsInstall: (
        ...a: Parameters<typeof beginPromptToolsInstall>
      ) => beginPromptToolsInstall(...a),
      beginPromptToolsUninstall: (
        ...a: Parameters<typeof beginPromptToolsUninstall>
      ) => beginPromptToolsUninstall(...a),
    } as never)
    beginPromptToolsUninstall.mockReset().mockResolvedValue(undefined)
    setPromptToolsModel.mockReset().mockResolvedValue(undefined)
  })

  it("offers Uninstall under a ready tool, asks first, and locks the tool once it is gone", async () => {
    const user = userEvent.setup()
    useStudioStore.setState({ promptToolsModels: installed() })
    listPromptToolsModels.mockResolvedValue(installed())
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    expect(screen.getByText("Ready UI")).toBeTruthy()
    await user.click(
      screen.getByRole("button", { name: "Uninstall Qwen3.5 4B" })
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(dialog).toHaveTextContent("Uninstall Qwen3.5 4B?")
    expect(dialog).toHaveTextContent(/about 8\.68 GB/)
    expect(dialog).toHaveTextContent(/or stop working/)
    expect(beginPromptToolsUninstall).not.toHaveBeenCalled()

    // The store's uninstall checks the models again: none is left now.
    beginPromptToolsUninstall.mockImplementationOnce(async () => {
      useStudioStore.setState({ promptToolsModels: missing() })
    })
    await user.click(within(dialog).getByRole("button", { name: "Uninstall" }))
    expect(beginPromptToolsUninstall).toHaveBeenCalledWith("qwen3.5-4b")
    await waitFor(() =>
      expect(screen.getByText(/Install Qwen3.5 4B/)).toBeTruthy()
    )
    expect(screen.queryByText("Ready UI")).toBeNull()
  })

  it("checking → missing → install / desktop guard / failed", async () => {
    const user = userEvent.setup()
    listPromptToolsModels.mockImplementation(
      () => new Promise(() => {}) // stay checking briefly
    )
    const { unmount } = render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    expect(screen.getByText(/Checking model/)).toBeTruthy()
    unmount()

    listPromptToolsModels.mockResolvedValue(missing())
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() =>
      expect(screen.getByText(/Install Qwen3.5 4B/)).toBeTruthy()
    )
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(beginPromptToolsInstall).toHaveBeenCalledWith("qwen3.5-4b")

    // The store already toasted; the gate keeps the reason by the button.
    beginPromptToolsInstall.mockRejectedValueOnce(new Error("no space left"))
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    // Plain words with a next step, the way the toast says it.
    expect((await screen.findByRole("alert")).textContent).toMatch(
      /^no space left If it keeps happening, use Copy diagnostics/
    )
    expect(notifyError).not.toHaveBeenCalled()

    isTauri.mockReturnValue(false)
    listPromptToolsModels.mockResolvedValue(missing())
    const { unmount: u2 } = render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() =>
      expect(screen.getByText(/require the desktop app/)).toBeTruthy()
    )
    u2()
  })

  it("ready children and list error → failed", async () => {
    listPromptToolsModels.mockResolvedValue(installed())
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Ready UI")).toBeTruthy())

    // A first check (nothing known yet) that fails says why.
    useStudioStore.setState({ promptToolsModels: null })
    listPromptToolsModels.mockRejectedValueOnce(new Error("weights boom"))
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText(/weights boom/)).toBeTruthy())
  })

  it("a failed first check offers Check again, which then shows the models", async () => {
    const user = userEvent.setup()
    useStudioStore.setState({ promptToolsModels: null })
    listPromptToolsModels.mockRejectedValueOnce(new Error("weights boom"))
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText(/weights boom/)).toBeTruthy())
    // No models to pick from yet, so no Install.
    expect(screen.queryByRole("button", { name: /^Install$/i })).toBeNull()

    listPromptToolsModels.mockResolvedValueOnce(missing())
    await user.click(screen.getByRole("button", { name: "Check again" }))
    await screen.findByRole("radiogroup", { name: "Model" })
    expect(screen.getByRole("button", { name: /^Install$/i })).toBeTruthy()
    expect(screen.queryByText(/weights boom/)).toBeNull()
  })

  it("remembers the answer, so a later visit shows the tool without Checking model", async () => {
    const ready = installed()
    listPromptToolsModels.mockResolvedValue(ready)
    const first = render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Ready UI")).toBeTruthy())
    first.unmount()

    // The re-check of the second visit is still out: the tool shows anyway.
    listPromptToolsModels.mockImplementation(() => new Promise(() => {}))
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    expect(screen.getByText("Ready UI")).toBeTruthy()
    expect(screen.queryByText(/Checking model/)).toBeNull()
    // It still re-checks quietly, once per visit.
    await waitFor(() => expect(listPromptToolsModels).toHaveBeenCalledTimes(2))
  })

  it("a quiet re-check that finds the model gone locks the tool again", async () => {
    useStudioStore.setState({
      promptToolsModels: installed(),
    })
    listPromptToolsModels.mockResolvedValue(missing())
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    expect(screen.getByText("Ready UI")).toBeTruthy()
    await waitFor(() =>
      expect(screen.getByText(/Install Qwen3.5 4B/)).toBeTruthy()
    )
  })

  it("installing / queued download cards", async () => {
    const user = userEvent.setup()
    listPromptToolsModels.mockResolvedValue(missing())
    useStudioStore.setState({
      downloadSnapshot: { active: dl(), paused: [], queued: [], history: [] },
      downloadSpeedBps: 100_000,
      beginPromptToolsInstall,
    } as never)

    const { unmount } = render(
      <ToolModelGate toolLabel="Tip">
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
      <ToolModelGate toolLabel="Tip">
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
    listPromptToolsModels.mockClear()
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
      expect(listPromptToolsModels.mock.calls.length).toBeGreaterThan(0)
    )
  })

  it("a download that fails after it was queued says why instead of going back to Install", async () => {
    const user = userEvent.setup()
    listPromptToolsModels.mockResolvedValue(missing())
    useStudioStore.setState({
      downloadSnapshot: { active: dl(), paused: [], queued: [], history: [] },
    })
    render(
      <ToolModelGate toolLabel="Tip">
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
    expect(beginPromptToolsInstall).toHaveBeenCalledWith("qwen3.5-4b")
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull())
  })

  it("a failed download with no reason still says it failed; a cancel does not", async () => {
    listPromptToolsModels.mockResolvedValue(missing())
    useStudioStore.setState({
      downloadSnapshot: {
        active: null,
        paused: [],
        queued: [],
        history: [dl({ status: "error", error: null })],
      },
    })
    const { unmount } = render(
      <ToolModelGate toolLabel="Tip">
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
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() =>
      expect(screen.getByText(/Install Qwen3.5 4B/)).toBeTruthy()
    )
    expect(screen.queryByRole("alert")).toBeNull()
  })

  it("says when Pause, Resume or Cancel fails", async () => {
    const user = userEvent.setup()
    listPromptToolsModels.mockResolvedValue(missing())
    pauseDownload.mockRejectedValueOnce(new Error("pause no"))
    cancelDownload.mockRejectedValueOnce(new Error("cancel no"))
    useStudioStore.setState({
      downloadSnapshot: { active: dl(), paused: [], queued: [], history: [] },
    })
    render(
      <ToolModelGate toolLabel="Tip">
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

  it("opens with whichever model is installed, and names it under the tool", async () => {
    // The 9B is recommended but only the 4B is installed: the tools run the 4B.
    listPromptToolsModels.mockResolvedValue(
      makePromptToolsModels({
        installed: ["qwen3.5-4b"],
        recommended: "qwen3.5-9b",
      })
    )
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Ready UI")).toBeTruthy())
    expect(screen.getByText("Qwen3.5 4B")).toBeTruthy()
  })

  it("installs the model recommended for this GPU, saying its size and GPU memory", async () => {
    const user = userEvent.setup()
    listPromptToolsModels.mockResolvedValue(
      makePromptToolsModels({ recommended: "qwen3.5-9b" })
    )
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() =>
      expect(screen.getByText(/Install Qwen3.5 9B/)).toBeTruthy()
    )
    expect(
      screen.getByRole("radio", {
        name: /Qwen3\.5 9B.*9\.08 GB download · needs about 12 GB of GPU memory/,
      })
    ).toBeTruthy()
    // Its license, named as a link (Apache-2.0: open, so no badge).
    expect(
      screen.getByRole("button", { name: "Open the Apache-2.0 license" })
    ).toBeTruthy()
    expect(screen.queryByText("Non-commercial")).toBeNull()
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(beginPromptToolsInstall).toHaveBeenCalledWith("qwen3.5-9b")
  })

  it("shows a non-download step of the install job", async () => {
    listPromptToolsModels.mockResolvedValue(missing())
    useStudioStore.setState({
      downloadSnapshot: {
        active: dl({
          total: null,
          downloaded: 0,
          steps: [
            {
              id: "s1",
              idx: 0,
              stepKind: "action",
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
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Qwen")).toBeTruthy())
    expect(screen.queryByText("Ready UI")).toBeNull()
  })
})

const MIB = 1024 * 1024
const GIB = 1024 * MIB

/** The install screen's two model radios, after the first check. */
async function modelRadios() {
  await screen.findByRole("radiogroup", { name: "Model" })
  return {
    big: screen.getByRole("radio", { name: /^Qwen3\.5 9B/ }),
    small: screen.getByRole("radio", { name: /^Qwen3\.5 4B/ }),
  }
}

describe("ToolModelGate install screen", () => {
  beforeEach(() => {
    isTauri.mockReturnValue(true)
    beginPromptToolsInstall.mockReset().mockResolvedValue(undefined)
    useStudioStore.setState({
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
      promptToolsModels: null,
      beginPromptToolsInstall: (
        ...a: Parameters<typeof beginPromptToolsInstall>
      ) => beginPromptToolsInstall(...a),
    } as never)
  })

  // What the host answers for each card (`prompt_tools::recommended_model`): the 9B from
  // 12 GB, else the 4B. Cards report a little under the size on the box.
  it.each([
    { card: "6 GB", vramBytes: 6 * GIB, want: "qwen3.5-4b", gb: 6 },
    { card: "8 GB", vramBytes: 8188 * MIB, want: "qwen3.5-4b", gb: 8 },
    { card: "12 GB", vramBytes: 12_282 * MIB, want: "qwen3.5-9b", gb: 12 },
    { card: "24 GB", vramBytes: 24 * GIB, want: "qwen3.5-9b", gb: 24 },
  ] as const)(
    "a $card card: the recommended model is badged and selected, and Install gets it",
    async ({ vramBytes, want, gb }) => {
      const user = userEvent.setup()
      listPromptToolsModels.mockResolvedValue(
        makePromptToolsModels({ recommended: want, vramBytes })
      )
      render(
        <ToolModelGate toolLabel="Tip">
          <p>Ready UI</p>
        </ToolModelGate>
      )
      const { big, small } = await modelRadios()
      const [chosen, other] =
        want === "qwen3.5-9b" ? [big, small] : [small, big]
      expect(chosen).toHaveAttribute("aria-checked", "true")
      expect(other).toHaveAttribute("aria-checked", "false")
      expect(chosen).toHaveTextContent(`Recommended for your GPU (${gb} GB)`)
      expect(other).not.toHaveTextContent(/Recommended/)
      expect(screen.queryByText(/couldn't read your GPU memory/)).toBeNull()
      await user.click(screen.getByRole("button", { name: /^Install$/i }))
      expect(beginPromptToolsInstall).toHaveBeenCalledWith(want)
    }
  )

  it("unknown GPU memory: the 4B is recommended and the screen says why", async () => {
    listPromptToolsModels.mockResolvedValue(
      makePromptToolsModels({ recommended: "qwen3.5-4b", vramBytes: null })
    )
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    const { big, small } = await modelRadios()
    expect(small).toHaveAttribute("aria-checked", "true")
    // No GPU memory to name in the badge.
    expect(within(small).getByText("Recommended")).toBeTruthy()
    expect(big).toHaveAttribute("aria-checked", "false")
    expect(screen.getByText(/We couldn't read your GPU memory/)).toBeTruthy()
    // The safe pick needs no warning.
    expect(screen.queryByText(/May be slow/)).toBeNull()
  })

  it("the other model can still be picked; the 9B on a small card warns first", async () => {
    const user = userEvent.setup()
    listPromptToolsModels.mockResolvedValue(
      makePromptToolsModels({
        recommended: "qwen3.5-4b",
        vramBytes: 8188 * MIB,
      })
    )
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    const { big } = await modelRadios()
    expect(screen.queryByText(/May be slow/)).toBeNull()
    await user.click(big)
    expect(big).toHaveAttribute("aria-checked", "true")
    expect(screen.getByText(/Install Qwen3\.5 9B/)).toBeTruthy()
    expect(
      screen.getByText("May be slow or run out of memory on 8 GB.")
    ).toBeTruthy()
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(beginPromptToolsInstall).toHaveBeenCalledWith("qwen3.5-9b")
  })

  it("no warning when the picked model fits the card", async () => {
    const user = userEvent.setup()
    listPromptToolsModels.mockResolvedValue(
      makePromptToolsModels({ recommended: "qwen3.5-9b", vramBytes: 24 * GIB })
    )
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    const { small } = await modelRadios()
    expect(screen.queryByText(/May be slow/)).toBeNull()
    await user.click(small)
    expect(screen.queryByText(/May be slow/)).toBeNull()
    await expectNoAxeViolations()
  })
})

describe("ToolModelGate model picker", () => {
  beforeEach(() => {
    isTauri.mockReturnValue(true)
    setPromptToolsModel.mockReset().mockResolvedValue(undefined)
    beginPromptToolsInstall.mockReset().mockResolvedValue(undefined)
    useStudioStore.setState({
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
      promptToolsModels: null,
      beginPromptToolsInstall: (
        ...a: Parameters<typeof beginPromptToolsInstall>
      ) => beginPromptToolsInstall(...a),
    } as never)
  })

  it("with one model installed, names it and offers the other one's Install", async () => {
    const user = userEvent.setup()
    listPromptToolsModels.mockResolvedValue(
      makePromptToolsModels({
        installed: ["qwen3.5-4b"],
        recommended: "qwen3.5-4b",
        vramBytes: 8188 * MIB,
      })
    )
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    await waitFor(() => expect(screen.getByText("Ready UI")).toBeTruthy())
    expect(screen.queryByRole("radiogroup", { name: "Model" })).toBeNull()
    expect(screen.getByText("Qwen3.5 4B")).toBeTruthy()
    // The 9B is a bigger model than this card suits: said before it is installed.
    expect(
      screen.getByText("May be slow or run out of memory on 8 GB.")
    ).toBeTruthy()
    // The model to install names its license too.
    expect(
      screen.getByRole("button", { name: "Open the Apache-2.0 license" })
    ).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Install Qwen3.5 9B" }))
    expect(beginPromptToolsInstall).toHaveBeenCalledWith("qwen3.5-9b")
  })

  it("with both installed, picks which one the tools run and saves it", async () => {
    const user = userEvent.setup()
    const both = makePromptToolsModels({
      installed: ["qwen3.5-9b", "qwen3.5-4b"],
      recommended: "qwen3.5-9b",
      vramBytes: 12_282 * MIB,
    })
    listPromptToolsModels.mockResolvedValue(both)
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    const picker = await screen.findByRole("radiogroup", { name: "Model" })
    const big = within(picker).getByRole("radio", { name: "Qwen3.5 9B" })
    const small = within(picker).getByRole("radio", { name: "Qwen3.5 4B" })
    expect(big).toHaveAttribute("aria-checked", "true")
    expect(screen.queryByRole("button", { name: /^Install Qwen/ })).toBeNull()

    await user.click(small)
    expect(setPromptToolsModel).toHaveBeenCalledWith("qwen3.5-4b")
    // The next run names it at once.
    expect(useStudioStore.getState().promptToolsModels?.active).toBe(
      "qwen3.5-4b"
    )
    expect(small).toHaveAttribute("aria-checked", "true")
    expect(
      screen.getByRole("button", { name: "Uninstall Qwen3.5 4B" })
    ).toBeTruthy()
    await expectNoAxeViolations()
  })

  it("a refused switch says why in plain words and shows the host's answer again", async () => {
    const user = userEvent.setup()
    const both = makePromptToolsModels({
      installed: ["qwen3.5-9b", "qwen3.5-4b"],
      recommended: "qwen3.5-9b",
    })
    listPromptToolsModels.mockResolvedValue(both)
    render(
      <ToolModelGate toolLabel="Tip">
        <p>Ready UI</p>
      </ToolModelGate>
    )
    const picker = await screen.findByRole("radiogroup", { name: "Model" })
    setPromptToolsModel.mockRejectedValueOnce(new Error("not installed"))
    await user.click(within(picker).getByRole("radio", { name: "Qwen3.5 4B" }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("not installed"),
        "Couldn't switch the model"
      )
    )
    await waitFor(() =>
      expect(useStudioStore.getState().promptToolsModels?.active).toBe(
        "qwen3.5-9b"
      )
    )
  })
})
