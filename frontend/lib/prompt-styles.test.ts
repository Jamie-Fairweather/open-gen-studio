import { describe, expect, it } from "vitest"
import {
  hasStyle,
  PROMPT_STYLES,
  toggleStyle,
  type PromptStyle,
} from "./prompt-styles"

const NOIR: PromptStyle = {
  id: "noir",
  label: "Noir",
  text: "film noir, high contrast",
}

describe("prompt styles", () => {
  it("adds a style's words after a comma", () => {
    expect(toggleStyle("a cat", NOIR)).toBe("a cat, film noir, high contrast")
    // Trailing commas and spaces are tidied first.
    expect(toggleStyle("a cat,  ", NOIR)).toBe(
      "a cat, film noir, high contrast"
    )
    // An empty prompt takes the words alone.
    expect(toggleStyle("", NOIR)).toBe("film noir, high contrast")
    expect(toggleStyle("   ", NOIR)).toBe("film noir, high contrast")
  })

  it("takes a style out again with the comma that joined it", () => {
    expect(toggleStyle("a cat, film noir, high contrast", NOIR)).toBe("a cat")
    expect(toggleStyle("film noir, high contrast", NOIR)).toBe("")
    // In the middle: the words around it are joined back with one comma.
    expect(toggleStyle("a cat, film noir, high contrast, at night", NOIR)).toBe(
      "a cat, at night"
    )
    expect(toggleStyle("Film Noir, High Contrast, a cat", NOIR)).toBe("a cat")
  })

  it("shows a chip as on while the prompt holds its words", () => {
    expect(hasStyle("a cat, film noir, high contrast", NOIR)).toBe(true)
    expect(hasStyle("a cat, film noir", NOIR)).toBe(false)
    const once = toggleStyle("a cat", NOIR)
    expect(hasStyle(once, NOIR)).toBe(true)
    expect(hasStyle(toggleStyle(once, NOIR), NOIR)).toBe(false)
  })

  it("offers styles with unique ids and words, and stacks them", () => {
    const ids = PROMPT_STYLES.map((s) => s.id)
    expect(new Set(ids).size).toBe(ids.length)
    const texts = PROMPT_STYLES.map((s) => s.text)
    expect(new Set(texts).size).toBe(texts.length)
    // No style's words hide inside another's, so each chip's on state is its own.
    for (const a of PROMPT_STYLES) {
      for (const b of PROMPT_STYLES) {
        if (a !== b) expect(hasStyle(b.text, a)).toBe(false)
      }
    }
    const [first, second] = PROMPT_STYLES
    const both = toggleStyle(toggleStyle("a cat", first), second)
    expect(hasStyle(both, first) && hasStyle(both, second)).toBe(true)
    expect(toggleStyle(both, first)).toBe(`a cat, ${second.text}`)
  })
})
