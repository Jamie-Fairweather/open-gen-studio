import { describe, expect, it } from "vitest"
import {
  launchMode,
  modeOfTab,
  parseLastMode,
  parseStartIn,
  SETTING_LAST_MODE,
  SETTING_START_IN,
} from "./app-mode"

describe("app-mode", () => {
  it("reads Start in, defaulting to Where I left off", () => {
    expect(SETTING_START_IN).toBe("start_in")
    expect(parseStartIn("chat")).toBe("chat")
    expect(parseStartIn(" studio ")).toBe("studio")
    expect(parseStartIn("last")).toBe("last")
    // Every install from before it, and every new one (setup never saves it).
    expect(parseStartIn(undefined)).toBe("last")
    expect(parseStartIn(null)).toBe("last")
    expect(parseStartIn("")).toBe("last")
    expect(parseStartIn("image")).toBe("last")
  })

  it("reads the last mode, defaulting to Studio", () => {
    expect(SETTING_LAST_MODE).toBe("ui_last_mode")
    expect(parseLastMode("chat")).toBe("chat")
    expect(parseLastMode(" chat ")).toBe("chat")
    expect(parseLastMode("studio")).toBe("studio")
    expect(parseLastMode(undefined)).toBe("studio")
    expect(parseLastMode("nope")).toBe("studio")
  })

  describe("the mode a launch opens in", () => {
    const on = { chatOn: true, setupDone: true }

    it("is where the app was left, by default", () => {
      expect(launchMode({ ...on, startIn: null, lastMode: "chat" })).toBe(
        "chat"
      )
      expect(launchMode({ ...on, startIn: "last", lastMode: "studio" })).toBe(
        "studio"
      )
      // Nothing saved yet (an install from before Chat): Studio, as it always was.
      expect(launchMode({ ...on, startIn: null, lastMode: null })).toBe(
        "studio"
      )
    })

    it("is the mode Start in forces, wherever the app was left", () => {
      expect(launchMode({ ...on, startIn: "studio", lastMode: "chat" })).toBe(
        "studio"
      )
      expect(launchMode({ ...on, startIn: "chat", lastMode: "studio" })).toBe(
        "chat"
      )
    })

    it("is Studio while Chat is off, or until setup is done", () => {
      for (const startIn of [null, "chat"]) {
        expect(
          launchMode({ ...on, chatOn: false, startIn, lastMode: "chat" })
        ).toBe("studio")
        expect(
          launchMode({ ...on, setupDone: false, startIn, lastMode: "chat" })
        ).toBe("studio")
      }
    })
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
