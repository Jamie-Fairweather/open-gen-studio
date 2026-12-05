/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

vi.mock("@/lib/host", async () => {
  const { createHostModuleMock } = await import("@/test/host-module-mock")
  const { makeGalleryRecipe } = await import("@/test/fixtures")
  return createHostModuleMock({
    parseGalleryRecipe: vi.fn((item: { metadataJson: string }) => {
      try {
        const m = JSON.parse(item.metadataJson)
        if (!m.prompt && !m.values) return null
        return makeGalleryRecipe({
          prompt: m.prompt ?? "",
          values: m.values ?? {},
        })
      } catch {
        return null
      }
    }),
  })
})
vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

import { AdvancedPanel } from "./advanced-panel"
import { StageImage, stageFrameStyle } from "./stage-image"
import { RefineInstallButton } from "./refine-install-button"
import { GalleryPanel } from "./gallery-panel"

describe("workspace simple", () => {
  it("advanced panel + stage image + install button", async () => {
    render(
      <AdvancedPanel open>
        <span>child</span>
      </AdvancedPanel>
    )
    expect(screen.getByText("Advanced")).toBeInTheDocument()
    expect(screen.getByText("child")).toBeInTheDocument()

    expect(stageFrameStyle(16, 9).aspectRatio).toContain("16")

    const onOpen = vi.fn()
    const onLoad = vi.fn()
    const { rerender } = render(
      <StageImage
        src="/a.png"
        width={100}
        height={100}
        onOpen={onOpen}
        onLoad={onLoad}
      />
    )
    const img = screen.getByRole("button", { name: /Open fullscreen/i })
    await userEvent.click(img)
    expect(onOpen).toHaveBeenCalled()
    fireEvent.keyDown(img, { key: "Enter" })
    fireEvent.keyDown(img, { key: " " })
    fireEvent.keyDown(img, { key: "x" })
    const image = img.querySelector("img")!
    Object.defineProperty(image, "naturalWidth", { value: 200 })
    Object.defineProperty(image, "naturalHeight", { value: 100 })
    fireEvent.load(image)
    expect(onLoad).toHaveBeenCalled()

    rerender(
      <StageImage src="/b.png" width={50} height={50} overlay className="x" />
    )
    expect(document.querySelector(".pointer-events-none")).toBeTruthy()

    const onLoadZero = vi.fn()
    render(
      <StageImage
        src="/zero.png"
        width={100}
        height={100}
        onOpen={onOpen}
        onLoad={onLoadZero}
      />
    )
    const zeroImg = screen
      .getByRole("button", { name: /Open fullscreen/i })
      .querySelector("img")!
    Object.defineProperty(zeroImg, "naturalWidth", {
      configurable: true,
      value: 0,
    })
    Object.defineProperty(zeroImg, "naturalHeight", {
      configurable: true,
      value: 0,
    })
    fireEvent.load(zeroImg)
    expect(onLoadZero).toHaveBeenCalled()

    const onInstall = vi.fn()
    const { rerender: ri } = render(
      <RefineInstallButton
        installing
        queued={false}
        busy={false}
        downloadLabel="d"
        downloadAriaLabel="d"
        queuedAriaLabel="q"
        installingAriaLabel="i"
        onInstall={onInstall}
      />
    )
    expect(screen.getByLabelText("i")).toHaveAttribute("aria-disabled", "true")
    ri(
      <RefineInstallButton
        installing={false}
        queued
        busy={false}
        downloadLabel="d"
        downloadAriaLabel="d"
        queuedAriaLabel="q"
        installingAriaLabel="i"
        onInstall={onInstall}
      />
    )
    expect(screen.getByLabelText("q")).toHaveAttribute("aria-disabled", "true")
    ri(
      <RefineInstallButton
        installing={false}
        queued={false}
        busy={false}
        downloadLabel="d"
        downloadAriaLabel="d"
        queuedAriaLabel="q"
        installingAriaLabel="i"
        onInstall={onInstall}
      />
    )
    await userEvent.click(screen.getByLabelText("d"))
    expect(onInstall).toHaveBeenCalled()
  })

  it("gallery panel tiles and live", async () => {
    const item = {
      id: "g1",
      path: "/a.png",
      thumbnailPath: "/t.png",
      thumbnailRev: 0,
      jobId: null,
      createdAt: 0,
      favorite: false,
      category: "image" as const,
      metadataJson: JSON.stringify({ prompt: "hi", values: { seed: 1 } }),
    }
    const onSelect = vi.fn()
    const onDelete = vi.fn(async () => {})
    const onCopy = vi.fn()
    const onReveal = vi.fn()
    const onReusePrompt = vi.fn()
    const onReuseSettings = vi.fn()
    const onImageToPrompt = vi.fn()
    const onSelectLive = vi.fn()

    const { rerender } = render(
      <GalleryPanel
        open
        items={[]}
        selectedId={null}
        onSelect={onSelect}
        onDelete={onDelete}
        onCopy={onCopy}
        onReveal={onReveal}
        onReusePrompt={onReusePrompt}
        onReuseSettings={onReuseSettings}
      />
    )
    expect(screen.getByText(/Generate something/i)).toBeInTheDocument()

    rerender(
      <GalleryPanel
        open
        items={[item]}
        selectedId="g1"
        onSelect={onSelect}
        onDelete={onDelete}
        onCopy={onCopy}
        onReveal={onReveal}
        onReusePrompt={onReusePrompt}
        onReuseSettings={onReuseSettings}
        onImageToPrompt={onImageToPrompt}
        showLive
        livePreviewSrc="/live.png"
        followLive={false}
        onSelectLive={onSelectLive}
      />
    )
    // Clicking the selected tile again keeps it on stage.
    await userEvent.click(screen.getByLabelText("Image: hi"))
    expect(onSelect).toHaveBeenCalledWith("g1")
    expect(onSelect).not.toHaveBeenCalledWith(null)
    // Everything but Favourite and Delete is in the tile's ⋯ menu.
    const fromMenu = async (name: string) => {
      await userEvent.click(screen.getByLabelText("More actions"))
      await userEvent.click(await screen.findByRole("menuitem", { name }))
    }
    await fromMenu("Copy to clipboard")
    expect(onCopy).toHaveBeenCalledWith("g1")
    await fromMenu("Image to Prompt")
    expect(onImageToPrompt).toHaveBeenCalled()
    await fromMenu("Reuse prompt")
    expect(onReusePrompt).toHaveBeenCalled()
    await fromMenu("Reuse all settings")
    expect(onReuseSettings).toHaveBeenCalled()
    await userEvent.click(screen.getByLabelText("Delete"))
    expect(onDelete).toHaveBeenCalled()
    await userEvent.click(screen.getByLabelText("Reveal in Explorer"))
    expect(onReveal).toHaveBeenCalled()
    await userEvent.click(screen.getByLabelText("Follow live preview"))
    expect(onSelectLive).toHaveBeenCalled()

    rerender(
      <GalleryPanel
        open
        items={[item]}
        selectedId={null}
        onSelect={onSelect}
        onDelete={onDelete}
        onCopy={onCopy}
        onReveal={onReveal}
        onReusePrompt={onReusePrompt}
        onReuseSettings={onReuseSettings}
        showLive
        livePreviewSrc={null}
        followLive
        onSelectLive={onSelectLive}
      />
    )
    expect(
      screen.getByLabelText("Stop following live preview")
    ).toBeInTheDocument()

    rerender(
      <GalleryPanel
        open
        items={[
          {
            ...item,
            metadataJson: "{}",
          },
        ]}
        selectedId="g1"
        onSelect={onSelect}
        onDelete={onDelete}
        onCopy={onCopy}
        onReveal={onReveal}
        onReusePrompt={onReusePrompt}
        onReuseSettings={onReuseSettings}
      />
    )
    expect(screen.queryByLabelText("Reuse all settings")).toBeNull()

    rerender(
      <GalleryPanel
        open
        items={[
          {
            ...item,
            thumbnailPath: null,
            metadataJson: JSON.stringify({ values: { seed: 1 } }),
          },
        ]}
        selectedId={null}
        onSelect={onSelect}
        onDelete={onDelete}
        onCopy={onCopy}
        onReveal={onReveal}
        onReusePrompt={onReusePrompt}
        onReuseSettings={onReuseSettings}
      />
    )
    await userEvent.click(screen.getByLabelText("Image with no prompt"))
    expect(onSelect).toHaveBeenCalledWith("g1")

    rerender(
      <GalleryPanel
        open
        items={[item]}
        selectedId={null}
        onSelect={onSelect}
        onDelete={onDelete}
        onCopy={onCopy}
        onReveal={onReveal}
        onReusePrompt={onReusePrompt}
        onReuseSettings={onReuseSettings}
        showLive
        livePreviewSrc="/live.png"
        followLive={false}
      />
    )
    expect(screen.queryByLabelText("Follow live preview")).toBeNull()
  })
})
