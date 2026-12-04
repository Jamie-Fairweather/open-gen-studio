import { describe, expect, it } from "vitest"
import { imageFileProblem, MAX_IMAGE_BYTES } from "./raw-image"

const file = (type: string, size = 10) => ({ type, size })

describe("imageFileProblem", () => {
  it("lets PNG, JPEG and WebP through, and files with no type for the host to judge", () => {
    for (const type of ["image/png", "image/jpeg", "image/webp", ""]) {
      expect(imageFileProblem(file(type))).toBeNull()
    }
    expect(imageFileProblem(file("image/png", MAX_IMAGE_BYTES))).toBeNull()
  })

  it("names the image type it can't use", () => {
    expect(imageFileProblem(file("image/heic"))).toBe(
      "HEIC images can't be used here. Use a PNG, JPEG or WebP image."
    )
    expect(imageFileProblem(file("image/avif"))).toMatch(/^AVIF images/)
    expect(imageFileProblem(file("image/x-ms-bmp"))).toMatch(/^BMP images/)
    expect(imageFileProblem(file("image/svg+xml"))).toMatch(/^SVG images/)
  })

  it("refuses other files and images over the cap", () => {
    expect(imageFileProblem(file("application/pdf"))).toMatch(/isn't an image/)
    expect(imageFileProblem(file("image/png", MAX_IMAGE_BYTES + 1))).toBe(
      "That image is 51 MB. Use one under 50 MB."
    )
  })
})
