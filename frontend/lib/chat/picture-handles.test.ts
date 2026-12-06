import { describe, expect, it } from "vitest"
import {
  makeChatAsset,
  makeChatMessageView,
  makeGalleryItem,
} from "@/test/fixtures"
import { pictureHandles, splitReplyHandles } from "./picture-handles"

describe("pictureHandles", () => {
  it("numbers the branch's pictures the way the host does", () => {
    const g1 = makeGalleryItem({ id: "g1" })
    const g2 = makeGalleryItem({ id: "g2" })
    const messages = [
      makeChatMessageView({ id: "u1", role: "user" }, [
        makeChatAsset({
          idx: 0,
          role: "input",
          galleryItem: null,
          path: "C:/lib/chat/t1/inputs/a.png",
        }),
      ]),
      makeChatMessageView({ id: "m1" }, [
        makeChatAsset({ idx: 0, galleryItem: g1 }),
        // Masks and change masks get no handle.
        makeChatAsset({
          idx: 1,
          role: "change_mask",
          galleryItem: null,
          path: "C:/m.png",
        }),
        // Nothing left to show: no handle.
        makeChatAsset({ idx: 2, galleryItem: null, deleted: true }),
        makeChatAsset({ idx: 3, galleryItem: g2 }),
      ]),
      // A Gallery picture sent again keeps its handle.
      makeChatMessageView({ id: "u2", role: "user" }, [
        makeChatAsset({ idx: 0, role: "input", galleryItem: g1 }),
      ]),
    ]
    const handles = pictureHandles(messages)
    expect([...handles.keys()]).toEqual(["img_1", "img_2", "img_3"])
    expect(handles.get("img_1")?.asset.path).toBe("C:/lib/chat/t1/inputs/a.png")
    expect(handles.get("img_2")).toMatchObject({
      messageId: "m1",
      asset: { idx: 0 },
    })
    expect(handles.get("img_3")).toMatchObject({
      messageId: "m1",
      asset: { idx: 3 },
    })
  })
})

describe("splitReplyHandles", () => {
  it("splits text around the handles", () => {
    expect(splitReplyHandles("Here is img_2, next to img_10.")).toEqual([
      { kind: "text", text: "Here is " },
      { kind: "handle", handle: "img_2" },
      { kind: "text", text: ", next to " },
      { kind: "handle", handle: "img_10" },
      { kind: "text", text: "." },
    ])
  })

  it("leaves text without handles whole, and ignores lookalikes", () => {
    expect(splitReplyHandles("A fox in the snow.")).toEqual([
      { kind: "text", text: "A fox in the snow." },
    ])
    expect(splitReplyHandles("myimg_2 img_x")).toEqual([
      { kind: "text", text: "myimg_2 img_x" },
    ])
    expect(splitReplyHandles("")).toEqual([])
  })
})
