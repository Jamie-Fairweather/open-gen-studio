/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import type { UpscaleModelInfo } from "@/lib/host"
import { RefineControls } from "./refine-controls"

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
