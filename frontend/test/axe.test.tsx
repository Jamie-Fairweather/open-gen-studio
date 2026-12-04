/** @vitest-environment jsdom */
import { render } from "@testing-library/react"
import { describe, expect, it } from "vitest"
import { axeViolations, expectNoAxeViolations } from "./axe"

describe("axe helper", () => {
  it("passes clean markup", async () => {
    render(
      <main>
        <h1>Title</h1>
        <h2>
          <button type="button">Open Alpha</button>
        </h2>
      </main>
    )
    await expectNoAxeViolations()
  })

  it("catches a nameless button and a skipped heading level", async () => {
    render(
      <main>
        <h1>Title</h1>
        <h4>Too deep</h4>
        <button type="button" />
      </main>
    )
    const ids = (await axeViolations()).map((v) => v.id)
    expect(ids).toContain("button-name")
    expect(ids).toContain("heading-order")
  })
})
