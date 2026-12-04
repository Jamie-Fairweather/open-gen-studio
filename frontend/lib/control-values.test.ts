import { describe, expect, it } from "vitest"
import {
  controlDefaultNumber,
  isNumberControl,
  normalizeControlNumber,
  normalizeControlValues,
} from "./control-values"
import { makeControl } from "@/test/fixtures"

// Shapes as Rust sends them (see `recipe::controls::number_range`).
const seed = makeControl({
  id: "seed",
  type: "number",
  default: 0,
  min: 0,
  max: Number.MAX_SAFE_INTEGER,
  step: 1,
  integer: true,
})
const turboSteps = makeControl({
  id: "steps",
  type: "number",
  default: 8,
  min: 1,
  max: 16,
  step: 1,
  integer: true,
})
const cfg = makeControl({
  id: "cfg",
  type: "number",
  default: 7,
  min: 1,
  max: 20,
  step: 0.1,
  integer: false,
})
const guidance = makeControl({
  id: "guidance",
  type: "number",
  default: 3.5,
  min: 1,
  max: 10,
  step: 0.1,
  integer: false,
})
const width = makeControl({
  id: "width",
  type: "number",
  default: 1024,
  min: 64,
  max: 16384,
  step: 8,
  integer: true,
})
const prompt = makeControl({ id: "prompt", type: "textarea" })

describe("normalizeControlNumber", () => {
  it("keeps the seed a non-negative whole number", () => {
    expect(normalizeControlNumber(seed, -5)).toBe(0)
    expect(normalizeControlNumber(seed, 12.6)).toBe(13)
    expect(normalizeControlNumber(seed, "42")).toBe(42)
    expect(normalizeControlNumber(seed, 2 ** 60)).toBe(Number.MAX_SAFE_INTEGER)
  })

  it("restores the default for a cleared field or junk, never 0", () => {
    for (const junk of [
      null,
      undefined,
      "",
      "  ",
      "abc",
      NaN,
      Infinity,
      true,
    ]) {
      expect(normalizeControlNumber(turboSteps, junk)).toBe(8)
      expect(normalizeControlNumber(guidance, junk)).toBe(3.5)
    }
  })

  it("clamps steps to the model's range", () => {
    expect(normalizeControlNumber(turboSteps, 30)).toBe(16)
    expect(normalizeControlNumber(turboSteps, 0)).toBe(1)
    expect(normalizeControlNumber(turboSteps, 4.4)).toBe(4)
  })

  it("stores what a CFG slider shows: a reused 0.8 becomes 1", () => {
    expect(normalizeControlNumber(cfg, 0.8)).toBe(1)
    expect(normalizeControlNumber(cfg, 25)).toBe(20)
    expect(normalizeControlNumber(cfg, 3.25)).toBe(3.25)
  })

  it("keeps decimal guidance decimal", () => {
    expect(normalizeControlNumber(guidance, 3.5)).toBe(3.5)
    expect(normalizeControlNumber(guidance, "2.7")).toBe(2.7)
    expect(normalizeControlNumber(guidance, -1)).toBe(1)
  })

  it("rounds and clamps sizes", () => {
    expect(normalizeControlNumber(width, 0)).toBe(64)
    expect(normalizeControlNumber(width, 1023.6)).toBe(1024)
  })

  it("only refuses junk on a control without a range", () => {
    const bare = makeControl({ id: "bare", type: "number", default: 2 })
    expect(normalizeControlNumber(bare, -3.5)).toBe(-3.5)
    expect(normalizeControlNumber(bare, "")).toBe(2)
    const noDefault = makeControl({ id: "x", type: "number", min: 5 })
    expect(controlDefaultNumber(noDefault)).toBe(5)
    expect(normalizeControlNumber(noDefault, "?")).toBe(5)
  })
})

describe("normalizeControlValues", () => {
  it("fixes number controls and leaves text, unknown and unset keys alone", () => {
    const values = {
      seed: -1,
      steps: "",
      cfg: 0.5,
      prompt: "  a cat ",
      loras: [{ id: "l" }],
    }
    expect(
      normalizeControlValues([seed, turboSteps, cfg, guidance, prompt], values)
    ).toEqual({
      seed: 0,
      steps: 8,
      cfg: 1,
      prompt: "  a cat ",
      loras: [{ id: "l" }],
    })
    // The input is not changed in place.
    expect(values.seed).toBe(-1)
  })

  it("knows which controls hold numbers", () => {
    expect(isNumberControl(seed)).toBe(true)
    expect(isNumberControl(makeControl({ id: "s", type: "slider" }))).toBe(true)
    expect(isNumberControl(prompt)).toBe(false)
  })
})
