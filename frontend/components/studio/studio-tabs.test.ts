import { describe, expect, it } from "vitest"
import {
  MEDIA_TABS,
  SETTINGS_TAB,
  STUDIO_TABS,
  UTILITY_TABS,
  tabFromPath,
} from "./studio-tabs"

describe("studio-tabs", () => {
  it("shows only the media kinds that can generate", () => {
    // Video and Audio stay hidden until a Blueprint of that kind can run.
    expect(MEDIA_TABS.map((tab) => tab.id)).toEqual(["image"])
    expect(UTILITY_TABS.length).toBe(3)
    expect(SETTINGS_TAB.id).toBe("settings")
    expect(STUDIO_TABS.length).toBe(5)
  })

  it("maps path segments to tabs, landing anything without a tab on Image", () => {
    expect(tabFromPath("/")).toBe("image")
    expect(tabFromPath("/image")).toBe("image")
    expect(tabFromPath("/creator")).toBe("creator")
    expect(tabFromPath("/downloads")).toBe("downloads")
    expect(tabFromPath("/tools")).toBe("tools")
    expect(tabFromPath("/tools/image-to-prompt")).toBe("tools")
    expect(tabFromPath("/settings")).toBe("settings")
    expect(tabFromPath("/video")).toBe("image")
    expect(tabFromPath("/audio/x")).toBe("image")
    expect(tabFromPath("/nope")).toBe("image")
  })
})
