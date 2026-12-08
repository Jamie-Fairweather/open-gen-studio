/** @vitest-environment jsdom */
import { render, screen, waitFor } from "@testing-library/react"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { DownloadJobView, DownloadSnapshot } from "@/lib/host"
import { OPEN_SIZE_CAPS } from "@/test/fixtures"
import {
  FirstRunInstallProgress,
  previewBlueprintSteps,
} from "./first-run-install-progress"

vi.mock("@/lib/host/blueprints", () => ({
  getBlueprint: vi.fn(),
}))

import { getBlueprint } from "@/lib/host/blueprints"

function step(
  partial: Partial<DownloadJobView["steps"][number]> & {
    id: string
    label: string
  }
): DownloadJobView["steps"][number] {
  return {
    idx: 0,
    stepKind: "http",
    status: "queued",
    bytesDone: 0,
    bytesTotal: null,
    error: null,
    checking: null,
    ...partial,
  }
}

function job(
  partial: Partial<DownloadJobView> & { id: string }
): DownloadJobView {
  return {
    spec: { kind: "runtime", engine: "comfyui" },
    title: "ComfyUI",
    kind: "runtime",
    status: "running",
    error: null,
    createdAt: 0,
    updatedAt: 0,
    steps: [],
    activeLabel: null,
    downloaded: 0,
    total: null,
    providers: [],
    ...partial,
  }
}

function snap(partial: Partial<DownloadSnapshot> = {}): DownloadSnapshot {
  return { active: null, paused: [], queued: [], history: [], ...partial }
}

describe("previewBlueprintSteps", () => {
  it("uses model filenames when available", () => {
    const steps = previewBlueprintSteps({
      id: "krea",
      name: "Krea",
      modelCount: 2,
      models: [
        {
          filename: "a.safetensors",
          path: "diffusion_models",
          url: "https://x/a",
          ready: false,
        },
        {
          filename: "b.safetensors",
          path: "vae",
          url: "https://x/b",
          ready: false,
        },
      ],
    })
    expect(steps.map((s) => s.label)).toEqual([
      "a.safetensors",
      "b.safetensors",
    ])
  })

  it("falls back to modelCount placeholders when urls are missing", () => {
    const steps = previewBlueprintSteps({
      id: "krea",
      name: "Krea",
      modelCount: 2,
      models: [],
    })
    expect(steps.map((s) => s.label)).toEqual([
      "Download model 1",
      "Download model 2",
    ])
  })

  it("falls back to a single install action when there are no models", () => {
    const steps = previewBlueprintSteps({
      id: "krea",
      name: "Krea",
      modelCount: 0,
      models: [],
    })
    expect(steps).toEqual([
      expect.objectContaining({
        id: "blueprint-preview-krea",
        label: "Install Krea",
        status: "queued",
      }),
    ])
  })
})

describe("FirstRunInstallProgress", () => {
  beforeEach(() => {
    vi.mocked(getBlueprint).mockReset()
    vi.mocked(getBlueprint).mockResolvedValue({
      id: "krea2-turbo",
      name: "Krea 2 Turbo",
      category: "image",
      description: "",
      source: "official",
      runtime: "comfy",
      minimumVramGb: null,
      modelCount: 1,
      modelsReady: 0,
      controls: [],
      sizeCaps: OPEN_SIZE_CAPS,
      models: [
        {
          filename: "krea.safetensors",
          path: "diffusion_models",
          url: "https://x/krea",
          ready: false,
        },
      ],
    })
  })

  it("numbers Comfy steps 1–4 and Blueprint steps from 5", () => {
    const runtime = job({
      id: "r1",
      steps: [
        step({ id: "a", label: "Download ComfyUI", status: "done", idx: 0 }),
        step({
          id: "b",
          label: "Extract",
          status: "done",
          idx: 1,
          stepKind: "action",
        }),
        step({
          id: "c",
          label: "Configure",
          status: "done",
          idx: 2,
          stepKind: "action",
        }),
        step({
          id: "d",
          label: "Prepare Python",
          status: "done",
          idx: 3,
          stepKind: "action",
        }),
      ],
      status: "done",
    })
    const blueprint = job({
      id: "b1",
      kind: "blueprint",
      spec: { kind: "blueprint", id: "krea2-turbo" },
      title: "Krea 2 Turbo",
      status: "running",
      steps: [
        step({
          id: "m1",
          label: "Download model",
          status: "running",
          idx: 0,
          bytesDone: 50,
          bytesTotal: 100,
        }),
      ],
      downloaded: 50,
      total: 100,
    })

    render(
      <FirstRunInstallProgress
        snapshot={snap({ active: blueprint, history: [runtime] })}
        blueprintId="krea2-turbo"
        comfyReady
        speedBps={0}
        runtimeMessage={null}
        error={null}
        onRetry={vi.fn()}
      />
    )

    const items = screen.getAllByRole("listitem")
    expect(items.map((el) => el.textContent)).toEqual(
      expect.arrayContaining([
        expect.stringMatching(/^✓\s*1\.\s*Download ComfyUI/),
        expect.stringMatching(/^✓\s*4\.\s*Prepare Python/),
        expect.stringMatching(/^●\s*5\.\s*Download model/),
      ])
    )
  })

  it("shows a big model being checked after its download as Checking…", () => {
    const runtime = job({
      id: "r1",
      status: "done",
      steps: [step({ id: "a", label: "Download ComfyUI", status: "done" })],
    })
    const blueprint = job({
      id: "b1",
      kind: "blueprint",
      spec: { kind: "blueprint", id: "krea2-turbo" },
      title: "Krea 2 Turbo",
      steps: [
        step({
          id: "m1",
          label: "krea.safetensors",
          status: "running",
          bytesDone: 1000,
          bytesTotal: 1000,
          checking: { file: "krea.safetensors", checked: 420, size: 1000 },
        }),
      ],
      downloaded: 1000,
      total: 1000,
    })

    render(
      <FirstRunInstallProgress
        snapshot={snap({ active: blueprint, history: [runtime] })}
        blueprintId="krea2-turbo"
        comfyReady
        speedBps={5_000_000}
        runtimeMessage={null}
        error={null}
        onRetry={vi.fn()}
      />
    )

    const model = screen
      .getAllByRole("listitem")
      .find((el) => el.textContent?.includes("krea.safetensors"))
    expect(model?.textContent).toMatch(/Checking… 42%$/)
    expect(model?.textContent).not.toMatch(/100%/)
    expect(screen.getByText("Checking krea.safetensors… 42%")).toBeTruthy()
  })

  it("shows the ComfyUI archive check on the Extract step", () => {
    const runtime = job({
      id: "r1",
      steps: [
        step({ id: "a", label: "Download ComfyUI", status: "done" }),
        step({
          id: "b",
          label: "Extract",
          status: "running",
          stepKind: "action",
          checking: { file: "ComfyUI.7z", checked: 3, size: 4 },
        }),
      ],
    })

    render(
      <FirstRunInstallProgress
        snapshot={snap({ active: runtime })}
        blueprintId={null}
        comfyReady={false}
        speedBps={0}
        runtimeMessage="Checking the ComfyUI download…"
        error={null}
        onRetry={vi.fn()}
      />
    )

    const extract = screen
      .getAllByRole("listitem")
      .find((el) => el.textContent?.includes("Extract"))
    expect(extract?.textContent).toMatch(/Checking… 75%$/)
    expect(screen.getByText("Checking ComfyUI.7z… 75%")).toBeTruthy()
  })

  it("shows Comfy and blueprint steps while Comfy is still running", async () => {
    const runtime = job({
      id: "r1",
      status: "running",
      steps: [
        step({
          id: "a",
          label: "Download ComfyUI",
          status: "running",
          idx: 0,
          bytesDone: 10,
          bytesTotal: 100,
        }),
        step({
          id: "b",
          label: "Extract",
          status: "queued",
          idx: 1,
          stepKind: "action",
        }),
        step({
          id: "c",
          label: "Configure",
          status: "queued",
          idx: 2,
          stepKind: "action",
        }),
        step({
          id: "d",
          label: "Prepare Python",
          status: "queued",
          idx: 3,
          stepKind: "action",
        }),
      ],
    })
    const blueprint = job({
      id: "b1",
      kind: "blueprint",
      spec: { kind: "blueprint", id: "krea2-turbo" },
      title: "Krea 2 Turbo",
      status: "queued",
      steps: [
        step({ id: "m1", label: "Install custom nodes", stepKind: "action" }),
        step({ id: "m2", label: "flux.safetensors" }),
      ],
    })

    render(
      <FirstRunInstallProgress
        snapshot={snap({ active: runtime, paused: [], queued: [blueprint] })}
        blueprintId="krea2-turbo"
        comfyReady={false}
        speedBps={0}
        runtimeMessage={null}
        error={null}
        onRetry={vi.fn()}
      />
    )

    const items = screen.getAllByRole("listitem")
    expect(items).toHaveLength(6)
    expect(items[0]?.textContent).toMatch(/1\.\s*Download ComfyUI/)
    expect(items[4]?.textContent).toMatch(/5\.\s*Install custom nodes/)
    expect(items[5]?.textContent).toMatch(/6\.\s*flux\.safetensors/)
  })

  it("previews blueprint steps before the job is enqueued", async () => {
    render(
      <FirstRunInstallProgress
        snapshot={snap()}
        blueprintId="krea2-turbo"
        comfyReady={false}
        speedBps={0}
        runtimeMessage={null}
        error={null}
        onRetry={vi.fn()}
      />
    )

    await waitFor(() => {
      const items = screen.getAllByRole("listitem")
      expect(items).toHaveLength(5)
      expect(items[4]?.textContent).toMatch(/5\.\s*krea\.safetensors/)
    })
  })

  it("falls back when blueprint detail fetch fails", async () => {
    vi.mocked(getBlueprint).mockRejectedValue(new Error("missing"))
    render(
      <FirstRunInstallProgress
        snapshot={snap()}
        blueprintId="krea2-turbo"
        comfyReady={false}
        speedBps={0}
        runtimeMessage={null}
        error={null}
        onRetry={vi.fn()}
      />
    )

    await waitFor(() => {
      const items = screen.getAllByRole("listitem")
      expect(items).toHaveLength(5)
      expect(items[4]?.textContent).toMatch(/5\.\s*Install krea2-turbo/)
    })
  })

  it("shows the newest finished runtime job, not an older one", () => {
    // History arrives newest first.
    const newest = job({
      id: "r-new",
      status: "done",
      steps: [step({ id: "n", label: "Newest run step", status: "done" })],
    })
    const older = job({
      id: "r-old",
      status: "error",
      steps: [step({ id: "o", label: "Older run step", status: "error" })],
    })
    render(
      <FirstRunInstallProgress
        snapshot={snap({ history: [newest, older] })}
        blueprintId={null}
        comfyReady
        speedBps={0}
        runtimeMessage={null}
        error={null}
        onRetry={vi.fn()}
      />
    )
    expect(screen.getByText(/Newest run step/)).toBeInTheDocument()
    expect(screen.queryByText(/Older run step/)).toBeNull()
  })

  it("falls back to done Comfy steps when runtime job is gone", async () => {
    render(
      <FirstRunInstallProgress
        snapshot={snap()}
        blueprintId="krea2-turbo"
        comfyReady
        speedBps={0}
        runtimeMessage={null}
        error={null}
        onRetry={vi.fn()}
      />
    )
    await waitFor(() => {
      const items = screen.getAllByRole("listitem")
      expect(items.length).toBeGreaterThanOrEqual(5)
      expect(items[0]?.textContent).toMatch(/^✓\s*1\.\s*Download ComfyUI/)
      // The runtime installs only ComfyUI: no extensions step after Python.
      expect(items[3]?.textContent).toMatch(/^✓\s*4\.\s*Prepare Python/)
      expect(items[4]?.textContent).not.toMatch(/Install extensions/)
    })
  })

  it("keeps the status title on the active step, not nested runtime chatter", () => {
    const runtime = job({
      id: "r1",
      status: "running",
      steps: [
        step({
          id: "a",
          label: "Download ComfyUI",
          status: "done",
          idx: 0,
        }),
        step({
          id: "b",
          label: "Extract",
          status: "done",
          idx: 1,
          stepKind: "action",
        }),
        step({
          id: "c",
          label: "Configure",
          status: "done",
          idx: 2,
          stepKind: "action",
        }),
        step({
          id: "d",
          label: "Prepare Python",
          status: "running",
          idx: 3,
          stepKind: "action",
        }),
      ],
    })

    render(
      <FirstRunInstallProgress
        snapshot={snap({ active: runtime })}
        blueprintId="krea2-turbo"
        comfyReady={false}
        speedBps={0}
        runtimeMessage="Bootstrapping pip…"
        error={null}
        onRetry={vi.fn()}
      />
    )

    expect(screen.getByText("Prepare Python…")).toBeTruthy()
    expect(screen.queryByText("Bootstrapping pip…")).toBeNull()
  })

  it("still shows extract percent progress from the runtime message", () => {
    const runtime = job({
      id: "r1",
      status: "running",
      steps: [
        step({
          id: "a",
          label: "Download ComfyUI",
          status: "done",
          idx: 0,
        }),
        step({
          id: "b",
          label: "Extract",
          status: "running",
          idx: 1,
          stepKind: "action",
        }),
      ],
    })

    render(
      <FirstRunInstallProgress
        snapshot={snap({ active: runtime })}
        blueprintId="krea2-turbo"
        comfyReady={false}
        speedBps={0}
        runtimeMessage="Extracting archive… 42%"
        error={null}
        onRetry={vi.fn()}
      />
    )

    expect(screen.getByText(/Extracting archive/)).toBeTruthy()
    // The Extract row shows its own %; the bar shows setup as a whole.
    expect(screen.getAllByText("42%").length).toBeGreaterThan(0)
  })

  it("shows one whole-number % for all of setup that carries on into the Blueprint", () => {
    const runtimeDone = job({
      id: "r1",
      status: "done",
      steps: [
        step({ id: "a", label: "Download ComfyUI", status: "done" }),
        step({ id: "b", label: "Extract", status: "done", stepKind: "action" }),
      ],
    })
    const blueprint = job({
      id: "b1",
      kind: "blueprint",
      spec: { kind: "blueprint", id: "krea2-turbo" },
      title: "Krea 2 Turbo",
      status: "running",
      downloaded: 333,
      total: 1000,
      steps: [
        step({
          id: "m",
          label: "krea.safetensors",
          status: "running",
          bytesDone: 333,
          bytesTotal: 1000,
        }),
      ],
    })

    const { container } = render(
      <FirstRunInstallProgress
        snapshot={snap({ active: blueprint, history: [runtimeDone] })}
        blueprintId="krea2-turbo"
        comfyReady
        speedBps={0}
        runtimeMessage={null}
        error={null}
        onRetry={vi.fn()}
      />
    )

    // ComfyUI's 30% plus a third of the Blueprint's 70% → 53.31%, shown as 53%.
    expect(screen.getByText("53%")).toBeTruthy()
    expect(container.textContent).not.toMatch(/\d+\.\d+%/)
    const bar = container.querySelector('[role="progressbar"]')
    expect(Number(bar?.getAttribute("aria-valuenow"))).toBeCloseTo(53.31)
  })

  it("keeps the bar alive during a Python step that reports no %", () => {
    const runtime = job({
      id: "r1",
      status: "running",
      steps: [
        step({ id: "a", label: "Download ComfyUI", status: "done" }),
        step({
          id: "d",
          label: "Prepare Python",
          status: "running",
          stepKind: "action",
        }),
      ],
    })

    const { container } = render(
      <FirstRunInstallProgress
        snapshot={snap({ active: runtime })}
        blueprintId="krea2-turbo"
        comfyReady={false}
        speedBps={0}
        runtimeMessage="Preparing pip…"
        error={null}
        onRetry={vi.fn()}
      />
    )

    const track = container.querySelector('[data-slot="progress-track"]')
    expect(track).toHaveAttribute("data-working")
    // Half of ComfyUI's steps are done, so the bar isn't empty either: 15%.
    expect(screen.getByText("15%")).toBeTruthy()
  })

  it("says when setup is paused and stops the busy pulse", () => {
    const runtime = job({
      id: "r1",
      status: "paused",
      steps: [
        step({ id: "a", label: "Download ComfyUI", status: "done" }),
        step({
          id: "d",
          label: "Prepare Python",
          status: "paused",
          stepKind: "action",
        }),
      ],
    })

    const { container } = render(
      <FirstRunInstallProgress
        snapshot={snap({ active: runtime })}
        blueprintId="krea2-turbo"
        comfyReady={false}
        speedBps={0}
        runtimeMessage={null}
        error={null}
        onRetry={vi.fn()}
      />
    )

    expect(screen.getByText("Paused · 15%")).toBeTruthy()
    const track = container.querySelector('[data-slot="progress-track"]')
    expect(track).not.toHaveAttribute("data-working")
  })

  it("shows an install error alert and retry", () => {
    const onRetry = vi.fn()
    render(
      <FirstRunInstallProgress
        snapshot={snap({})}
        blueprintId="krea2-turbo"
        comfyReady={false}
        speedBps={0}
        runtimeMessage={null}
        error="queue did not start"
        onRetry={onRetry}
      />
    )

    const alert = screen.getByRole("alert")
    expect(alert).toHaveTextContent("Install failed")
    expect(alert).toHaveTextContent("queue did not start")
    expect(screen.getByText("Failed")).toBeTruthy()
    screen.getByRole("button", { name: "Retry" }).click()
    expect(onRetry).toHaveBeenCalled()
  })

  it("hides retry when the parent footer owns it", () => {
    render(
      <FirstRunInstallProgress
        snapshot={snap({})}
        blueprintId="krea2-turbo"
        comfyReady={false}
        speedBps={0}
        runtimeMessage={null}
        error="boom"
        onRetry={vi.fn()}
        hideRetry
      />
    )

    expect(screen.getByRole("alert")).toHaveTextContent("boom")
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull()
  })
})
