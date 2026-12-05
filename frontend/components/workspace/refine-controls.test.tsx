/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import type { UpscaleModelInfo } from "@/lib/host"
import { RefineControls } from "./refine-controls"
import { makeLicense } from "@/test/fixtures"

const models: UpscaleModelInfo[] = [
  {
    id: "sr4",
    name: "4x SR",
    description: "",
    filename: "sr4.pth",
    url: "",
    scale: 4,
    kind: "sr",
    ready: true,
    isDefault: false,
    license: makeLicense(),
  },
]

describe("RefineControls USDU sliders", () => {
  it.each(["flux2", "ideogram4", "sdxl"])(
    "shows steps and denoise for %s",
    (arch) => {
      render(
        <RefineControls
          enabled
          onEnabledChange={vi.fn()}
          modelId="sr4"
          onModelIdChange={vi.fn()}
          usduEnabled
          onUsduEnabledChange={vi.fn()}
          usduScale={2}
          onUsduScaleChange={vi.fn()}
          usduSteps={12}
          onUsduStepsChange={vi.fn()}
          usduDenoise={0.2}
          onUsduDenoiseChange={vi.fn()}
          models={models}
          usduReady
          installingId={null}
          queuedIds={[]}
          pendingIds={[]}
          onInstallModel={vi.fn()}
          onEnsureUsdu={vi.fn()}
          width={1024}
          height={1024}
          arch={arch}
        />
      )
      expect(screen.getByText("Steps")).toBeInTheDocument()
      expect(screen.getByText("12")).toBeInTheDocument()
      expect(screen.getByText("Denoise")).toBeInTheDocument()
      expect(screen.getByText("0.20")).toBeInTheDocument()
      expect(
        screen.queryByText(/reuses the Blueprint sampler/i)
      ).not.toBeInTheDocument()
    }
  )
})

describe("RefineControls upscale model license", () => {
  it("shows the picked model's license and badges a non-commercial one", () => {
    const ultraSharp: UpscaleModelInfo = {
      ...models[0],
      id: "4x-ultrasharp",
      name: "4x UltraSharp",
      license: makeLicense({
        name: "CC BY-NC-SA 4.0",
        commercialUse: "no",
        terms: "Non-commercial use only.",
      }),
    }
    const props = {
      enabled: true,
      onEnabledChange: vi.fn(),
      onModelIdChange: vi.fn(),
      usduEnabled: false,
      onUsduEnabledChange: vi.fn(),
      usduScale: 2 as const,
      onUsduScaleChange: vi.fn(),
      usduSteps: 12,
      onUsduStepsChange: vi.fn(),
      usduDenoise: 0.2,
      onUsduDenoiseChange: vi.fn(),
      models: [models[0], ultraSharp],
      usduReady: true,
      installingId: null,
      queuedIds: [],
      pendingIds: [],
      onInstallModel: vi.fn(),
      onEnsureUsdu: vi.fn(),
      arch: "sdxl",
    }
    const view = render(<RefineControls {...props} modelId="4x-ultrasharp" />)
    expect(
      screen.getByRole("button", { name: "Open the CC BY-NC-SA 4.0 license" })
    ).toBeInTheDocument()
    expect(screen.getByText("Non-commercial")).toBeInTheDocument()
    expect(screen.getByText(/Non-commercial use only\./)).toBeInTheDocument()

    // An open license is named too, with no badge.
    view.rerender(<RefineControls {...props} modelId="sr4" />)
    expect(
      screen.getByRole("button", { name: "Open the Apache-2.0 license" })
    ).toBeInTheDocument()
    expect(screen.queryByText("Non-commercial")).not.toBeInTheDocument()
  })
})
