/** @vitest-environment jsdom */
import type React from "react"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import { formatBytes } from "@/lib/format"
import { expectNoAxeViolations } from "@/test/axe"
import { makePromptToolsModels } from "@/test/fixtures"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock()
})

import { ChatModelStep } from "./chat-model-step"

const GB = 1024 ** 3

function renderStep(
  props: Partial<React.ComponentProps<typeof ChatModelStep>>
) {
  return render(
    <ChatModelStep
      models={makePromptToolsModels({ vramBytes: 8 * GB })}
      loadError={null}
      selectedId={null}
      onSelect={() => {}}
      onRetry={async () => {}}
      onContinue={() => {}}
      onBack={() => {}}
      {...props}
    />
  )
}

function card(name: string) {
  return screen.getByText(name).closest("button")!
}

describe("ChatModelStep", () => {
  it("has no axe violations", async () => {
    renderStep({})
    await expectNoAxeViolations(document.body)
  })

  it("shows both models with their download size and GPU memory need from the host", () => {
    const models = makePromptToolsModels({ vramBytes: 8 * GB })
    renderStep({ models })
    for (const model of models.models) {
      expect(card(model.name)).toHaveTextContent(
        `${formatBytes(model.downloadBytes)} download · needs about ${model.vramGb} GB of GPU memory`
      )
    }
  })

  it("preselects the model the host recommends for this GPU", () => {
    renderStep({
      models: makePromptToolsModels({
        recommended: "qwen3.5-4b",
        vramBytes: 8 * GB,
      }),
    })
    expect(card("Qwen3.5 4B")).toHaveAttribute("aria-pressed", "true")
    expect(card("Qwen3.5 9B")).toHaveAttribute("aria-pressed", "false")
    expect(card("Qwen3.5 4B")).toHaveTextContent(
      "Recommended for your GPU (8 GB)"
    )
  })

  it("preselects the 9B on a 12 GB GPU", () => {
    renderStep({
      models: makePromptToolsModels({
        recommended: "qwen3.5-9b",
        vramBytes: 12 * GB,
      }),
    })
    expect(card("Qwen3.5 9B")).toHaveAttribute("aria-pressed", "true")
  })

  it("keeps the user's own pick, and continues with what it shows", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const onContinue = vi.fn()
    const { rerender } = renderStep({ onSelect, onContinue })
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(onContinue).toHaveBeenLastCalledWith("qwen3.5-4b")

    await user.click(card("Qwen3.5 9B"))
    expect(onSelect).toHaveBeenCalledWith("qwen3.5-9b")
    rerender(
      <ChatModelStep
        models={makePromptToolsModels({ vramBytes: 8 * GB })}
        loadError={null}
        selectedId="qwen3.5-9b"
        onSelect={onSelect}
        onRetry={async () => {}}
        onContinue={onContinue}
        onBack={() => {}}
      />
    )
    expect(card("Qwen3.5 9B")).toHaveAttribute("aria-pressed", "true")
    expect(card("Qwen3.5 9B")).toHaveTextContent(
      "May be slow or run out of memory on 8 GB."
    )
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(onContinue).toHaveBeenLastCalledWith("qwen3.5-9b")
  })

  it("has no skip: only Back and Continue, and Continue waits for the list", () => {
    renderStep({ models: null })
    expect(screen.getByText("Checking the chat models…")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled()
    expect(
      screen.queryByRole("button", { name: /skip|later/i })
    ).not.toBeInTheDocument()
  })

  it("shows a failed list with Retry", async () => {
    const user = userEvent.setup()
    const onRetry = vi.fn(async () => {})
    renderStep({ models: null, loadError: "library unreadable", onRetry })
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled()
    await user.click(screen.getByRole("button", { name: "Retry" }))
    expect(onRetry).toHaveBeenCalledOnce()
  })
})
