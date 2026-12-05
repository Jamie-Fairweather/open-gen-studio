import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { LoraPack } from "@/lib/host"

vi.mock("@/components/ui/slider", () => ({
  Slider: ({
    onValueChange,
    "aria-label": label,
  }: {
    onValueChange?: (v: number[] | number) => void
    "aria-label"?: string
  }) => (
    <button
      type="button"
      aria-label={label}
      onClick={() => {
        onValueChange?.([1.25])
        onValueChange?.(1.5)
        onValueChange?.("bad" as unknown as number)
        onValueChange?.(Number.NaN as unknown as number)
      }}
    >
      slider
    </button>
  ),
}))

import { LoraStack } from "./lora-stack"

function pack(partial: Partial<LoraPack> = {}): LoraPack {
  return {
    id: "p1",
    name: "Style",
    description: "d",
    source: "mine",
    triggerWords: [],
    defaultStrength: 1,
    strengthMin: 0,
    strengthMax: 2,
    arches: ["flux"],
    variants: [
      {
        arch: "flux",
        filename: "a.safetensors",
        path: "/a",
        url: "u",
        ready: true,
        triggerWords: [],
        license: null,
      },
    ],
    variantsReady: 1,
    variantCount: 1,
    thumbnailPath: null,
    helperFor: [],
    ...partial,
  }
}

describe("LoraStack", () => {
  it("empty compatible / empty stack / stack with install and slider", async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const onInstall = vi.fn()
    const onOpen = vi.fn()

    const { rerender } = render(
      <LoraStack
        arch="sdxl"
        packs={[pack()]}
        stack={[]}
        onChange={onChange}
        onInstallVariant={onInstall}
        onOpenLibrary={onOpen}
      />
    )
    // None of the user's own: the picker (behind Add LoRA) says how to add one.
    expect(
      screen.getByText(/You haven't added a LoRA for this model family yet/)
    ).toBeTruthy()
    await user.click(screen.getByRole("button", { name: /Add LoRA/i }))
    expect(onOpen).toHaveBeenCalledTimes(1)

    // An Official pack is never one of the user's own picks.
    rerender(
      <LoraStack
        arch="flux"
        packs={[pack({ source: "official" })]}
        stack={[]}
        onChange={onChange}
        onInstallVariant={onInstall}
        onOpenLibrary={onOpen}
      />
    )
    expect(
      screen.getByText(/You haven't added a LoRA for this model family yet/)
    ).toBeTruthy()

    rerender(
      <LoraStack
        arch="flux"
        packs={[pack()]}
        stack={[]}
        onChange={onChange}
        onInstallVariant={onInstall}
        onOpenLibrary={onOpen}
      />
    )
    expect(screen.getByText(/Stack optional packs/)).toBeTruthy()
    await user.click(screen.getByRole("button", { name: /Add LoRA/i }))
    expect(onOpen).toHaveBeenCalled()

    const notReady = pack({
      variants: [
        {
          arch: "flux",
          filename: "a.safetensors",
          path: "",
          url: "u",
          ready: false,
          triggerWords: [],
          license: null,
        },
      ],
      variantsReady: 0,
    })
    rerender(
      <LoraStack
        arch="flux"
        packs={[notReady, pack({ id: "p2", name: "Ready", strengthMax: 10 })]}
        stack={[
          { id: "p1", strength: 0.5 },
          { id: "p2", strength: 1 },
          { id: "missing", strength: 1 },
        ]}
        onChange={onChange}
        onInstallVariant={onInstall}
        onOpenLibrary={onOpen}
        installingKey="p1:flux"
        queuedKeys={["other:flux"]}
      />
    )
    expect(screen.getAllByText(/Downloading/).length).toBeGreaterThan(0)
    expect(screen.getByText("missing")).toBeTruthy()

    rerender(
      <LoraStack
        arch="flux"
        packs={[notReady]}
        stack={[{ id: "p1", strength: 1 }]}
        onChange={onChange}
        onInstallVariant={onInstall}
        onOpenLibrary={onOpen}
        queuedKeys={["p1:flux"]}
      />
    )
    expect(screen.getAllByText("Queued").length).toBeGreaterThan(0)

    rerender(
      <LoraStack
        arch="flux"
        packs={[notReady]}
        stack={[{ id: "p1", strength: 1 }]}
        onChange={onChange}
        onInstallVariant={onInstall}
        onOpenLibrary={onOpen}
      />
    )
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(onInstall).toHaveBeenCalledWith("p1", "flux")

    // invalid arch short-circuits install
    onInstall.mockClear()
    rerender(
      <LoraStack
        arch="not-an-arch"
        packs={[
          pack({
            arches: ["not-an-arch"],
            variants: [
              {
                arch: "not-an-arch",
                filename: "x",
                path: "",
                url: "",
                ready: false,
                triggerWords: [],
                license: null,
              },
            ],
          }),
        ]}
        stack={[{ id: "p1", strength: 1 }]}
        onChange={onChange}
        onInstallVariant={onInstall}
        onOpenLibrary={onOpen}
      />
    )
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(onInstall).not.toHaveBeenCalled()

    rerender(
      <LoraStack
        arch="flux"
        packs={[
          pack({ strengthMin: 0, strengthMax: 1 }),
          pack({ id: "p2", name: "B" }),
        ]}
        stack={[
          { id: "p1", strength: 0.75 },
          { id: "p2", strength: 0.5 },
        ]}
        onChange={onChange}
        onInstallVariant={onInstall}
        onOpenLibrary={onOpen}
      />
    )
    expect(screen.getByText("0.75")).toBeTruthy()
    // Each slider is named after its pack.
    expect(screen.getByLabelText("B strength")).toBeTruthy()
    await user.click(screen.getByLabelText("Style strength"))
    expect(onChange).toHaveBeenCalledWith([
      expect.objectContaining({ id: "p1", strength: 1.25 }),
      expect.objectContaining({ id: "p2", strength: 0.5 }),
    ])
    await user.click(screen.getByLabelText("Remove Style"))
    expect(onChange).toHaveBeenCalledWith([
      expect.objectContaining({ id: "p2", strength: 0.5 }),
    ])
  })

  it("runs an SDXL LoRA on Pony and installs the SDXL file", async () => {
    const user = userEvent.setup()
    const onInstall = vi.fn()
    const xl = pack({
      arches: ["sdxl"],
      variants: [
        {
          arch: "sdxl",
          filename: "xl.safetensors",
          path: "",
          url: "u",
          ready: false,
          triggerWords: [],
          license: null,
        },
      ],
    })
    const { rerender } = render(
      <LoraStack
        arch="pony"
        packs={[xl]}
        stack={[{ id: "p1", strength: 1 }]}
        onChange={vi.fn()}
        onInstallVariant={onInstall}
        onOpenLibrary={vi.fn()}
      />
    )
    expect(screen.queryByText(/You haven't added a LoRA/)).toBeNull()
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(onInstall).toHaveBeenCalledWith("p1", "sdxl")

    // The download in flight is keyed by the SDXL file it fetches.
    rerender(
      <LoraStack
        arch="illustrious"
        packs={[xl]}
        stack={[{ id: "p1", strength: 1 }]}
        onChange={vi.fn()}
        onInstallVariant={onInstall}
        onOpenLibrary={vi.fn()}
        installingKey="p1:sdxl"
      />
    )
    expect(screen.getAllByText(/Downloading/).length).toBeGreaterThan(0)
  })

  it("names the stacked LoRAs this model leaves out", () => {
    render(
      <LoraStack
        arch="sdxl"
        packs={[pack(), pack({ id: "p2", name: "Grain" })]}
        stack={[]}
        skipped={[
          { id: "p1", strength: 1 },
          { id: "p2", strength: 1 },
          { id: "gone", strength: 1 },
        ]}
        onChange={vi.fn()}
        onInstallVariant={vi.fn()}
        onOpenLibrary={vi.fn()}
      />
    )
    expect(
      screen.getByText(
        /Not used with SDXL: Style, Grain, gone\. They aren't made for this model\./
      )
    ).toBeTruthy()
  })

  it("offers the Blueprint's helper LoRAs with their own Add row", async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const lightning = pack({
      id: "qwen-edit-lightning",
      name: "Qwen Image Edit Lightning",
      description: "Edits in 4 steps. Set Steps to 4 and CFG to 1.",
      source: "official",
      defaultStrength: 1,
      helperFor: ["qwen-image-edit-2511"],
      arches: ["qwen-image"],
      variants: [
        {
          arch: "qwen-image",
          filename: "lightning.safetensors",
          path: "loras",
          url: "u",
          ready: false,
          triggerWords: [],
          license: {
            name: "Apache-2.0",
            url: "https://example.com/license",
            commercialUse: "yes",
            terms: "Free for any use.",
          },
        },
      ],
    })
    const { rerender } = render(
      <LoraStack
        arch="qwen-image"
        packs={[lightning]}
        stack={[]}
        helpers={[lightning]}
        onChange={onChange}
        onInstallVariant={vi.fn()}
        onOpenLibrary={vi.fn()}
      />
    )
    expect(screen.getByText(/Set Steps to 4 and CFG to 1/)).toBeTruthy()
    // An Official file: its license, as on every Official row.
    expect(screen.getByText(/Free for any use/)).toBeTruthy()
    // The helper isn't one of the user's own LoRAs.
    expect(
      screen.getByText(/You haven't added a LoRA for this model family yet/)
    ).toBeTruthy()
    await user.click(
      screen.getByRole("button", { name: "Add Qwen Image Edit Lightning" })
    )
    expect(onChange).toHaveBeenCalledWith([
      { id: "qwen-edit-lightning", strength: 1 },
    ])

    // On the stack, it's an ordinary row and its Add row goes.
    rerender(
      <LoraStack
        arch="qwen-image"
        packs={[lightning]}
        stack={[{ id: "qwen-edit-lightning", strength: 1 }]}
        helpers={[lightning]}
        onChange={onChange}
        onInstallVariant={vi.fn()}
        onOpenLibrary={vi.fn()}
      />
    )
    expect(
      screen.queryByRole("button", { name: "Add Qwen Image Edit Lightning" })
    ).toBeNull()
    expect(screen.getByText("Needs download")).toBeTruthy()
  })
})
