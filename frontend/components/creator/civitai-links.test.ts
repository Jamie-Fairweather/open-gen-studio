import { describe, expect, it } from "vitest"
import { isCivitaiModelPage } from "./civitai-links"

describe("isCivitaiModelPage", () => {
  it("is true only for a bare model page", () => {
    const cases: [string, boolean][] = [
      ["https://civitai.com/models/123", true],
      ["https://civitai.com/models/123/some-lora", true],
      [" https://civitai.red/models/123/some-lora ", true],
      ["https://www.civitai.com/models/123", true],
      // One version, or one file: already pinned.
      ["https://civitai.com/models/123/some-lora?modelVersionId=456", false],
      ["https://civitai.com/api/download/models/456", false],
      ["https://civitai.com/api/download/models/456?type=Model", false],
      // Not a model page.
      ["https://civitai.com/models/not-a-number", false],
      ["https://civitai.com/user/someone", false],
      ["https://evil.example/models/123?src=civitai.com", false],
      ["https://civitai.com.evil.example/models/123", false],
      ["https://huggingface.co/models/123", false],
      ["civitai.com/models/123", false],
      ["", false],
    ]
    for (const [url, want] of cases) {
      expect(isCivitaiModelPage(url), url).toBe(want)
    }
  })
})
