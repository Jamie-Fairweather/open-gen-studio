import { describe, expect, it } from "vitest"
import { makeGalleryItem } from "@/test/fixtures"
import {
  chatDraftKey,
  EMPTY_CHAT_DRAFT,
  galleryDraftPicture,
  isEmptyChatDraft,
  NEW_CHAT_DRAFT,
  parseChatSession,
  serializeChatSession,
  SETTING_CHAT_SESSION,
  uploadDraftPicture,
  type ChatComposerDraft,
} from "./session"

const upload = uploadDraftPicture("C:/lib/prompt-tools/upload_a.png")
const draft = (partial: Partial<ChatComposerDraft>): ChatComposerDraft => ({
  ...EMPTY_CHAT_DRAFT,
  ...partial,
})

describe("chat session", () => {
  it("is saved under the setting the host keeps paths in", () => {
    // The Rust side stores the pictures' paths relative to the data folder under this key.
    expect(SETTING_CHAT_SESSION).toBe("ui_chat_session_v1")
  })

  it("keys a draft by its thread, or as a new chat", () => {
    expect(chatDraftKey("t1")).toBe("t1")
    expect(chatDraftKey(null)).toBe(NEW_CHAT_DRAFT)
  })

  it("shows an upload as itself, and a Gallery picture by its thumbnail", () => {
    expect(upload).toEqual({
      input: { kind: "file", path: "C:/lib/prompt-tools/upload_a.png" },
      path: "C:/lib/prompt-tools/upload_a.png",
      version: null,
    })
    expect(
      galleryDraftPicture(
        makeGalleryItem({
          id: "g1",
          path: "C:/lib/gallery/g1.png",
          thumbnailPath: "C:/lib/previews/g1.webp",
          thumbnailRev: 3,
        })
      )
    ).toEqual({
      input: { kind: "gallery", id: "g1" },
      path: "C:/lib/previews/g1.webp",
      version: "g1.3",
    })
    expect(
      galleryDraftPicture(
        makeGalleryItem({
          id: "g2",
          path: "C:/lib/gallery/g2.png",
          thumbnailPath: null,
        })
      )
    ).toMatchObject({ path: "C:/lib/gallery/g2.png", version: "g2" })
  })

  it("saves the open thread and every draft with something in it", () => {
    const saved = serializeChatSession({
      activeChatThreadId: "t1",
      chatDrafts: {
        t1: draft({ text: "make it blue", pictures: [upload] }),
        t2: draft({ continueFrom: { messageId: "m1", idx: 1 } }),
        [NEW_CHAT_DRAFT]: draft({ text: "later" }),
        empty: EMPTY_CHAT_DRAFT,
      },
    })
    expect(saved).toEqual({
      v: 1,
      threadId: "t1",
      drafts: {
        t1: draft({ text: "make it blue", pictures: [upload] }),
        t2: draft({ continueFrom: { messageId: "m1", idx: 1 } }),
        [NEW_CHAT_DRAFT]: draft({ text: "later" }),
      },
    })
    expect(parseChatSession(JSON.stringify(saved))).toEqual(saved)
  })

  it("reads no session from nothing, another version or broken JSON", () => {
    for (const raw of [null, undefined, "", "  ", "{", "[]", '{"v":2}']) {
      expect(parseChatSession(raw)).toBeNull()
    }
    expect(parseChatSession('{"v":1}')).toEqual({
      v: 1,
      threadId: null,
      drafts: {},
    })
  })

  it("leaves out what it can't read, and keeps the rest", () => {
    const parsed = parseChatSession(
      JSON.stringify({
        v: 1,
        threadId: 7,
        drafts: {
          t1: {
            text: "keep me",
            pictures: [
              upload,
              upload,
              { input: { kind: "file", path: "" }, path: "x" },
              { input: { kind: "gallery", id: "g1" } },
              { input: { kind: "nope" }, path: "x" },
              "junk",
            ],
            continueFrom: { messageId: "m1", idx: -1 },
          },
          t2: { text: "", pictures: [] },
          t3: "junk",
          "": { text: "no key" },
        },
      })
    )
    expect(parsed).toEqual({
      v: 1,
      threadId: null,
      drafts: { t1: draft({ text: "keep me", pictures: [upload] }) },
    })
  })

  it("knows an empty draft", () => {
    expect(isEmptyChatDraft(EMPTY_CHAT_DRAFT)).toBe(true)
    expect(isEmptyChatDraft(draft({ text: " " }))).toBe(false)
    expect(isEmptyChatDraft(draft({ pictures: [upload] }))).toBe(false)
    expect(
      isEmptyChatDraft(draft({ continueFrom: { messageId: "m", idx: 0 } }))
    ).toBe(false)
  })
})
