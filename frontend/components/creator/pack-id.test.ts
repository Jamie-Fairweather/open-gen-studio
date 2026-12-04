import { describe, expect, it } from "vitest"
import {
  cleanIdInput,
  idSuggestionFromError,
  slugify,
  suggestedIdFromError,
} from "./pack-id"

/** Same rule the backend applies to a new pack id. */
const VALID_NEW_ID = /^[a-z0-9][a-z0-9_-]{0,63}$/

describe("slugify", () => {
  it("lowercases, collapses separators, and trims edges", () => {
    expect(slugify("  Hello World!!  ")).toBe("hello-world")
    expect(slugify("My LoRA Pack")).toBe("my-lora-pack")
    expect(slugify("-edge-")).toBe("edge")
  })

  it("gives the same id for names that differ only in punctuation", () => {
    // The backend refuses the second save instead of overwriting the first.
    expect(slugify("My Flux!")).toBe(slugify("My Flux"))
  })

  it("caps at 64 characters without a trailing hyphen", () => {
    expect(slugify("a".repeat(80))).toHaveLength(64)
    const cut = slugify(`${"a".repeat(63)} b`)
    expect(cut).toBe("a".repeat(63))
    expect(cut).toMatch(VALID_NEW_ID)
  })

  it("drops accents from Latin letters", () => {
    expect(slugify("Café Crème")).toBe("cafe-creme")
    expect(slugify("Ñandú Señor")).toBe("nandu-senor")
  })

  it("keeps a valid non-empty id for non-Latin names", () => {
    for (const name of ["風景", "Пейзаж", "منظر", "🌄🌄", "!!!"]) {
      const id = slugify(name, "blueprint")
      expect(id).toMatch(/^blueprint-[a-z0-9]+$/)
      expect(id).toMatch(VALID_NEW_ID)
    }
    expect(slugify("風景", "lora")).toMatch(/^lora-[a-z0-9]+$/)
  })

  it("is stable per name and distinct across names", () => {
    expect(slugify("風景")).toBe(slugify("風景"))
    expect(slugify("風景")).not.toBe(slugify("夜景"))
  })

  it("keeps the Latin part of mixed names", () => {
    expect(slugify("Flux 風景")).toBe("flux")
  })

  it("returns empty only for an empty name", () => {
    expect(slugify("")).toBe("")
    expect(slugify("   ")).toBe("")
  })
})

describe("cleanIdInput", () => {
  it("lowercases and replaces characters the backend rejects", () => {
    expect(cleanIdInput("My Flux")).toBe("my-flux")
    expect(cleanIdInput("a_b/c")).toBe("a_b-c")
  })

  it("keeps a trailing hyphen while typing", () => {
    expect(cleanIdInput("my-")).toBe("my-")
  })

  it("caps at 64 characters", () => {
    expect(cleanIdInput("x".repeat(70))).toHaveLength(64)
  })
})

describe("suggestedIdFromError", () => {
  it("reads the free id out of a taken-id error", () => {
    expect(
      suggestedIdFromError(
        "A LoRA with the id 'detail-boost' already exists. Pick another id, such as 'detail-boost-2'."
      )
    ).toBe("detail-boost-2")
    expect(
      suggestedIdFromError(
        "An Official Blueprint with the id 'Old_Pack' already exists. Pick another id, such as 'old_pack-3'."
      )
    ).toBe("old_pack-3")
  })

  it("is null when the error names no free id", () => {
    expect(
      suggestedIdFromError(
        "A LoRA with the id 'x' already exists. Pick another id."
      )
    ).toBeNull()
    expect(suggestedIdFromError("name is required")).toBeNull()
  })
})

describe("idSuggestionFromError", () => {
  const taken =
    "A Blueprint with the id 'my-flux' already exists. Pick another id, such as 'my-flux-2'."

  it("pairs the refused id with the suggestion, from an Error or a string", () => {
    expect(idSuggestionFromError("my-flux", new Error(taken))).toEqual({
      taken: "my-flux",
      suggestion: "my-flux-2",
    })
    expect(idSuggestionFromError("my-flux", taken)).toEqual({
      taken: "my-flux",
      suggestion: "my-flux-2",
    })
  })

  it("offers nothing for other errors or a suggestion equal to the id", () => {
    expect(idSuggestionFromError("my-flux", "offline")).toBeNull()
    expect(idSuggestionFromError("my-flux-2", taken)).toBeNull()
  })
})
