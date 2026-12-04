import { describe, expect, it } from "vitest"
import type { DownloadJobView, DownloadSnapshot } from "@/lib/host"
import { makeDownloadJob } from "@/test/fixtures"
import {
  hasUnfinishedDownloads,
  providersMissingKeys,
  unfinishedJobs,
} from "./download-snapshot"

function snap(partial: Partial<DownloadSnapshot> = {}): DownloadSnapshot {
  return { active: null, paused: [], queued: [], history: [], ...partial }
}

const job = (id: string, partial: Partial<DownloadJobView> = {}) =>
  makeDownloadJob({ id, ...partial })

describe("unfinishedJobs", () => {
  it("lists the running job, then paused, then queued", () => {
    const s = snap({
      active: job("run"),
      paused: [job("p1"), job("p2")],
      queued: [job("q1")],
      history: [job("old")],
    })
    expect(unfinishedJobs(s).map((j) => j.id)).toEqual([
      "run",
      "p1",
      "p2",
      "q1",
    ])
    expect(unfinishedJobs(snap()).length).toBe(0)
  })
})

describe("hasUnfinishedDownloads", () => {
  it("counts paused jobs, not finished ones", () => {
    expect(hasUnfinishedDownloads(snap())).toBe(false)
    expect(hasUnfinishedDownloads(snap({ history: [job("h")] }))).toBe(false)
    expect(hasUnfinishedDownloads(snap({ paused: [job("p")] }))).toBe(true)
    expect(hasUnfinishedDownloads(snap({ queued: [job("q")] }))).toBe(true)
    expect(hasUnfinishedDownloads(snap({ active: job("a") }))).toBe(true)
  })
})

describe("providersMissingKeys", () => {
  const civitai = job("lora", { providers: ["civitAi"] })
  const hf = job("bp", { providers: ["huggingFace"] })
  const none = { huggingFace: false, civitAi: false }

  it("asks only for hosts an unfinished download needs", () => {
    // Skipped CivitAI, but nothing queued comes from it.
    expect(providersMissingKeys(snap({ active: hf }), none)).toEqual([
      "huggingFace",
    ])
    expect(
      providersMissingKeys(snap({ active: hf, paused: [civitai] }), none)
    ).toEqual(["huggingFace", "civitAi"])
    // A finished CivitAI job doesn't count.
    expect(providersMissingKeys(snap({ history: [civitai] }), none)).toEqual([])
  })

  it("leaves out hosts the app already has a key for, and lists each once", () => {
    const s = snap({ active: civitai, queued: [civitai, hf] })
    expect(
      providersMissingKeys(s, { huggingFace: true, civitAi: false })
    ).toEqual(["civitAi"])
    expect(
      providersMissingKeys(s, { huggingFace: true, civitAi: true })
    ).toEqual([])
  })
})
