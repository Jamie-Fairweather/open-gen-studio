import { describe, expect, it } from "vitest"

// The node project runs frontend/test/setup.ts too, but without a DOM it skips
// Testing Library. A `.ts` test that needs the DOM matchers must opt into jsdom, and
// fails loudly when it doesn't instead of passing by mistake.
describe("test setup without a DOM", () => {
  it("runs without a document", () => {
    expect(typeof document).toBe("undefined")
  })

  it("doesn't load the jest-dom matchers", () => {
    expect(() => expect(null).toBeInTheDocument()).toThrow(
      "Invalid Chai property: toBeInTheDocument"
    )
  })
})
