import { describe, expect, it } from "vitest"
import type { StudioStore } from "../studio-store-types"
import {
  selectCanGenerate,
  selectShowAdvancedRail,
  selectShowCreator,
  selectShowDownloads,
  selectShowGalleryRail,
  selectShowSettings,
  selectShowTools,
  selectStudioLabel,
  selectTabFlags,
} from "./select-tabs"

function s(studioTab: StudioStore["studioTab"]): StudioStore {
  return { studioTab } as StudioStore
}

describe("select-tabs", () => {
  it("derives tab flags and labels", () => {
    expect(selectStudioLabel(s("creator"))).toBe("Creator")
    // An unknown tab id (e.g. from an old session), or a kind with no tab yet, falls back to Image.
    expect(selectStudioLabel(s("nope" as StudioStore["studioTab"]))).toBe(
      "Image"
    )
    expect(selectStudioLabel(s("video"))).toBe("Image")
    expect(selectCanGenerate(s("image"))).toBe(true)
    expect(selectShowCreator(s("creator"))).toBe(true)
    expect(selectShowDownloads(s("downloads"))).toBe(true)
    expect(selectShowTools(s("tools"))).toBe(true)
    expect(selectShowSettings(s("settings"))).toBe(true)
    expect(selectShowGalleryRail(s("image"))).toBe(true)
    expect(selectShowGalleryRail(s("settings"))).toBe(false)
    expect(selectShowAdvancedRail(s("image"))).toBe(true)
    expect(selectShowAdvancedRail(s("video"))).toBe(false)
    expect(selectTabFlags(s("image"))).toMatchObject({
      canGenerate: true,
      showAdvancedRail: true,
      studioLabel: "Image",
      studioTab: "image",
    })
  })

  it("gives Chat neither the gallery rail nor Image's generate form", () => {
    expect(selectStudioLabel(s("chat"))).toBe("Chat")
    // Chat has no Gallery rail: its chat list opens the full-screen gallery…
    expect(selectShowGalleryRail(s("chat"))).toBe(false)
    // …but its pictures come from the conversation, not the Image prompt bar and rails.
    expect(selectCanGenerate(s("chat"))).toBe(false)
    expect(selectShowAdvancedRail(s("chat"))).toBe(false)
    expect(selectTabFlags(s("chat"))).toMatchObject({
      canGenerate: false,
      showCreator: false,
      showDownloads: false,
      showTools: false,
      showGalleryRail: false,
      showAdvancedRail: false,
      studioLabel: "Chat",
      studioTab: "chat",
    })
  })
})
