import { describe, expect, it } from "vitest"
import { modeOfTab, parseStartMode, SETTING_START_MODE } from "./app-mode"

describe("app-mode", () => {
  it("reads the saved start mode, defaulting to Studio", () => {
    expect(SETTING_START_MODE).toBe("start_mode")
    expect(parseStartMode("chat")).toBe("chat")
    expect(parseStartMode(" chat ")).toBe("chat")
    expect(parseStartMode("studio")).toBe("studio")
    // Installs from before Chat have no row: they open in Studio, as they always did.
    expect(parseStartMode(undefined)).toBe("studio")
    expect(parseStartMode(null)).toBe("studio")
    expect(parseStartMode("")).toBe("studio")
    expect(parseStartMode("image")).toBe("studio")
  })

  it("puts Chat in Chat, the Studio pages in Studio, and shares Downloads and Settings", () => {
    expect(modeOfTab("chat")).toBe("chat")
    for (const tab of [
      "image",
      "video",
      "audio",
      "tools",
      "creator",
    ] as const) {
      expect(modeOfTab(tab)).toBe("studio")
    }
    expect(modeOfTab("downloads")).toBeNull()
    expect(modeOfTab("settings")).toBeNull()
  })
})
