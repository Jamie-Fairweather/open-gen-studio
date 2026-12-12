import { describe, expect, it } from "vitest"
import { isCivitaiUrl } from "./civitai"

describe("isCivitaiUrl", () => {
  it("matches CivitAI's hosts and their subdomains", () => {
    for (const url of [
      "https://civitai.com/models/1",
      "https://civitai.red/models/1",
      "https://Civitai.COM/x",
      " https://civitai.com/api/download/models/1?type=Model ",
      "https://www.civitai.com/models/1",
      "https://image.civitai.red/x.png",
      "http://civitai.com/models/1",
    ]) {
      expect(isCivitaiUrl(url), url).toBe(true)
    }
  })

  it("does not match look-alikes or the name elsewhere in the URL", () => {
    for (const url of [
      "https://civitai.com.evil.example/file",
      "https://civitai.red.evil.example/file",
      "https://evil.example/?civitai.com",
      "https://evil.example/?x=civitai.red",
      "https://evil.example/civitai.com/models/1",
      "https://evil.example/#civitai.com",
      "https://notcivitai.com/models/1",
      "https://civitai.community/models/1",
      "https://civitai.com@evil.example/models/1",
      "https://huggingface.co/org/repo",
    ]) {
      expect(isCivitaiUrl(url), url).toBe(false)
    }
  })

  it("does not match strings that are not URLs", () => {
    for (const url of [
      "",
      "  ",
      "civitai.com/models/1",
      "not a url civitai.com",
    ]) {
      expect(isCivitaiUrl(url), url).toBe(false)
    }
  })
})
