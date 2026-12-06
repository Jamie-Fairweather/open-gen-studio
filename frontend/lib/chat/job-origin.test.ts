import { describe, expect, it } from "vitest"
import type { JobKind } from "@/lib/host"
import { isChatJob } from "./job-origin"

const PICTURE_KINDS: JobKind[] = [
  "generate",
  "upscale",
  "select-mask",
  "remove-background",
  "prompt-tools",
]
const CHAT = { threadId: "t1", messageId: "m1" }

describe("isChatJob", () => {
  it("is false for every kind the Image screens queue, unmarked", () => {
    for (const kind of PICTURE_KINDS) {
      expect(isChatJob({ kind }), kind).toBe(false)
      expect(isChatJob({ kind, chat: null }), kind).toBe(false)
    }
  })

  it("is true for every kind once a chat turn marked it", () => {
    for (const kind of PICTURE_KINDS) {
      expect(isChatJob({ kind, chat: CHAT }), kind).toBe(true)
    }
  })

  it("is true for the chat model's own turn, marked or not", () => {
    expect(isChatJob({ kind: "chat" })).toBe(true)
    expect(isChatJob({ kind: "chat", chat: CHAT })).toBe(true)
  })
})
