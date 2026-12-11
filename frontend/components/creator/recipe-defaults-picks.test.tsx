/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { ARCHES, ARCH_ITEMS, type ArchDef } from "@/lib/creator-arches"
import { RECIPE_ARCHES, RECIPE_ARCH_PROFILES } from "@/lib/generated/bindings"
import {
  COMFY_SAMPLER_ITEMS,
  COMFY_SCHEDULER_ITEMS,
} from "@/lib/comfy-samplers"

vi.mock("@/lib/host", () => ({
  setUserBlueprintThumbnail: vi.fn(),
  clearUserBlueprintThumbnail: vi.fn(),
  packThumbnailSrc: (p: string) => `asset://${p}`,
}))

import { RecipeDefaultsSection } from "./recipe-defaults-section"
import { RecipeIdentitySection } from "./recipe-identity-section"

/** The real Select, NumberField and inputs: what a person picks is what the form gets. */
function renderDefaults(arch: ArchDef, steps = 10, cfg = 5, guidance = 3) {
  const setters = {
    setSampler: vi.fn(),
    setScheduler: vi.fn(),
    setSteps: vi.fn(),
    setCfg: vi.fn(),
    setGuidance: vi.fn(),
  }
  render(
    <RecipeDefaultsSection
      archId={arch.id}
      arch={arch}
      sampler={arch.sampler}
      scheduler={arch.scheduler}
      steps={steps}
      cfg={cfg}
      guidance={guidance}
      allowNegative={false}
      setAllowNegative={vi.fn()}
      {...setters}
    />
  )
  return setters
}

const cfgArch = ARCHES.find((a) => a.id === "sdxl")!
const guidanceArch = ARCHES.find((a) => a.usesGuidance)!

describe("Blueprint defaults", () => {
  it("the sampler and scheduler picked are the ones the form keeps", async () => {
    const user = userEvent.setup()
    const { setSampler, setScheduler } = renderDefaults(cfgArch)
    const [samplerBox, schedulerBox] = screen.getAllByRole("combobox")

    const sampler = COMFY_SAMPLER_ITEMS.find(
      (i) => i.value !== cfgArch.sampler
    )!
    await user.click(samplerBox!)
    // Base UI opens a Select on the animation frame after mousedown, so the
    // list may not be there yet when the click resolves: wait for it.
    await user.click(await screen.findByRole("option", { name: sampler.label }))
    expect(setSampler).toHaveBeenCalledWith(sampler.value)

    const scheduler = COMFY_SCHEDULER_ITEMS.find(
      (i) => i.value !== cfgArch.scheduler
    )!
    await user.click(schedulerBox!)
    await user.click(
      await screen.findByRole("option", { name: scheduler.label })
    )
    expect(setScheduler).toHaveBeenCalledWith(scheduler.value)
  })

  it("a cleared Steps or CFG stays empty for Save to refuse; it never becomes 0", async () => {
    const user = userEvent.setup()
    const { setSteps, setCfg } = renderDefaults(cfgArch)

    await user.clear(screen.getByRole("textbox", { name: /Steps/ }))
    await user.tab()
    expect(setSteps).toHaveBeenLastCalledWith(null)

    await user.clear(screen.getByRole("textbox", { name: /CFG/ }))
    await user.tab()
    expect(setCfg).toHaveBeenLastCalledWith(null)

    expect(setSteps).not.toHaveBeenCalledWith(0)
    expect(setCfg).not.toHaveBeenCalledWith(0)
  })

  it("a model that uses guidance edits Guidance, not CFG", async () => {
    const user = userEvent.setup()
    const { setGuidance, setCfg } = renderDefaults(guidanceArch, 10, 1, 3)
    expect(screen.queryByRole("textbox", { name: /CFG/ })).toBeNull()

    const field = screen.getByRole("textbox", { name: /Guidance/ })
    await user.clear(field)
    await user.type(field, "4")
    await user.tab()
    expect(setGuidance).toHaveBeenLastCalledWith(4)

    await user.clear(field)
    await user.tab()
    expect(setGuidance).toHaveBeenLastCalledWith(null)
    expect(setCfg).not.toHaveBeenCalled()
  })

  it("each arch with its own scheduler node names it instead of offering a pick", () => {
    // Flux.2, Ideogram 4 and Ideogram 4.6: every arch the Rust profile says has no named
    // scheduler.
    const builtIn = RECIPE_ARCHES.filter(
      (id) => !RECIPE_ARCH_PROFILES[id].namedScheduler
    )
    expect(builtIn).toEqual(["flux2", "ideogram4", "ideogram4.6"])
    for (const id of builtIn) {
      const arch = ARCHES.find((a) => a.id === id)!
      const { unmount } = render(
        <RecipeDefaultsSection
          archId={id}
          arch={arch}
          sampler={arch.sampler}
          setSampler={vi.fn()}
          scheduler={arch.scheduler}
          setScheduler={vi.fn()}
          steps={10}
          setSteps={vi.fn()}
          cfg={1}
          setCfg={vi.fn()}
          guidance={3}
          setGuidance={vi.fn()}
          allowNegative={false}
          setAllowNegative={vi.fn()}
        />
      )
      // Only the sampler is a picker.
      expect(screen.getAllByRole("combobox")).toHaveLength(1)
      expect(screen.getByText(/Scheduler: .*\(built-in\)/)).toBeTruthy()
      unmount()
    }
  })

  it("Ideogram 4.6 has no CFG to set, only steps", () => {
    const arch = ARCHES.find((a) => a.id === "ideogram4.6")!
    renderDefaults(arch, 12, 1)
    expect(
      screen.getByText("Scheduler: Ideogram4Scheduler (built-in)")
    ).toBeTruthy()
    expect(screen.getByRole("textbox", { name: /Steps/ })).toBeTruthy()
    expect(screen.queryByRole("textbox", { name: /CFG/ })).toBeNull()
    expect(screen.queryByRole("textbox", { name: /Guidance/ })).toBeNull()
  })
})

describe("Blueprint model family", () => {
  it("picking a family applies that family", async () => {
    const user = userEvent.setup()
    const applyArch = vi.fn()
    render(
      <RecipeIdentitySection
        editing={false}
        busy={false}
        loadingEdit={false}
        thumbnailPath={null}
        pendingThumb={null}
        onPickThumbnail={vi.fn()}
        onClearThumbnail={vi.fn()}
        name=""
        setName={vi.fn()}
        id=""
        setIdTouched={vi.fn()}
        setIdManual={vi.fn()}
        archId="z-image"
        applyArch={applyArch}
        description=""
        setDescription={vi.fn()}
      />
    )
    const next = ARCH_ITEMS.find((i) => i.value !== "z-image")!
    await user.click(screen.getByRole("combobox"))
    const list = await screen.findByRole("listbox")
    await user.click(within(list).getByRole("option", { name: next.label }))
    expect(applyArch).toHaveBeenCalledWith(next.value)
  })
})
