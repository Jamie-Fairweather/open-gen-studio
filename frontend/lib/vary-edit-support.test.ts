import { readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"

import { RECIPE_ARCHES } from "@/lib/arch"
import { editSupported } from "@/lib/vary"

/**
 * The fixture Rust's `chat::choice::edit::edit_supported` is checked against too, so Chat
 * (in Rust) and the Studio's Edit agree on which Blueprints can edit.
 */
const FIXTURE = join(process.cwd(), "backend/src/chat/choice/edit_support.json")

type Case = { arch: string; flowType: string; editSupported: boolean }

const cases = (JSON.parse(readFileSync(FIXTURE, "utf8")) as { cases: Case[] })
  .cases

describe("editSupported and the shared edit-support fixture", () => {
  it("lists cases", () => {
    expect(cases.length).toBeGreaterThan(0)
  })

  it.each(cases)(
    "$arch / '$flowType' can edit: $editSupported",
    ({ arch, flowType, editSupported: want }) => {
      expect(editSupported(arch, flowType)).toBe(want)
    }
  )

  it("covers every arch the bindings list", () => {
    for (const arch of RECIPE_ARCHES) {
      expect(cases.some((c) => c.arch === arch)).toBe(true)
    }
  })
})
