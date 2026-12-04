/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { fireEvent, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const isTauri = vi.fn(() => true)
const notifyError = vi.fn()
const packThumbnailSrc = vi.fn((p: string) => `asset://${p}?v=1`)

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/host/runtime", () => ({ isTauri: () => isTauri() }))
vi.mock("@/lib/host", () => ({
  packThumbnailSrc: (p: string) => packThumbnailSrc(p),
}))
vi.mock("@/lib/notify", () => ({
  notifyError: (...a: Parameters<typeof notifyError>) => notifyError(...a),
}))

import {
  CreatorThumbnailField,
  type PendingThumbnail,
} from "./creator-thumbnail-field"

function file(name: string, type = "image/png") {
  return new File([new Uint8Array([1, 2, 3])], name, { type })
}

describe("CreatorThumbnailField", () => {
  it("takes a .jfif or a file named without a dot, judged by its type", async () => {
    const onPick = vi.fn<(pending: PendingThumbnail) => Promise<void>>(
      async () => {}
    )
    const { container } = render(
      <CreatorThumbnailField onPick={onPick} onClear={vi.fn()} />
    )
    const input = container.querySelector(
      'input[type="file"]'
    ) as HTMLInputElement
    fireEvent.change(input, {
      target: { files: [file("photo.jfif", "image/jpeg")] },
    })
    await waitFor(() => expect(onPick).toHaveBeenCalledTimes(1))
    fireEvent.change(input, { target: { files: [file("photo", "")] } })
    await waitFor(() => expect(onPick).toHaveBeenCalledTimes(2))
  })

  it("refuses other image types and huge files before sending them", async () => {
    const onPick = vi.fn()
    const { container } = render(
      <CreatorThumbnailField onPick={onPick} onClear={vi.fn()} />
    )
    const input = container.querySelector(
      'input[type="file"]'
    ) as HTMLInputElement
    fireEvent.change(input, {
      target: { files: [file("photo.heic", "image/heic")] },
    })
    await waitFor(() =>
      expect(notifyError).toHaveBeenCalledWith(
        "HEIC images can't be used here. Use a PNG, JPEG or WebP image.",
        "Thumbnail"
      )
    )
    const huge = file("huge.png")
    Object.defineProperty(huge, "size", { value: 60 * 1024 * 1024 })
    fireEvent.change(input, { target: { files: [huge] } })
    await waitFor(() =>
      expect(notifyError).toHaveBeenCalledWith(
        "That image is 60 MB. Use one under 50 MB.",
        "Thumbnail"
      )
    )
    expect(onPick).not.toHaveBeenCalled()
  })

  beforeEach(() => {
    vi.clearAllMocks()
    isTauri.mockReturnValue(true)
  })

  it("shows empty state and blocks pick when not tauri", async () => {
    isTauri.mockReturnValue(false)
    const onPick = vi.fn()
    const { container } = render(
      <CreatorThumbnailField onPick={onPick} onClear={vi.fn()} />
    )
    expect(screen.getByText("No thumbnail")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: /Add thumbnail/i })
    )
    const input = container.querySelector(
      'input[type="file"]'
    ) as HTMLInputElement
    fireEvent.change(input, { target: { files: [file("a.png")] } })
    await waitFor(() => expect(notifyError).toHaveBeenCalled())
    expect(onPick).not.toHaveBeenCalled()
  })

  it("picks file bytes, shows preview, and reports a failed pick or clear", async () => {
    const onPick = vi.fn<(pending: PendingThumbnail) => Promise<void>>(
      async () => {}
    )
    const onClear = vi.fn(async () => {
      throw new Error("clear fail")
    })
    const { container, rerender } = render(
      <CreatorThumbnailField
        savedPath="/saved.png"
        onPick={onPick}
        onClear={onClear}
      />
    )
    expect(packThumbnailSrc).toHaveBeenCalledWith("/saved.png")
    // Cache-busted so a replaced image at the same path shows up.
    expect(container.querySelector("img")?.getAttribute("src")).toBe(
      "asset:///saved.png?v=1"
    )
    await userEvent.click(screen.getByRole("button", { name: /Replace/i }))
    const input = container.querySelector(
      'input[type="file"]'
    ) as HTMLInputElement
    fireEvent.change(input, {
      target: { files: [file("shot.jpg", "image/jpeg")] },
    })
    await waitFor(() => expect(onPick).toHaveBeenCalled())
    // The raw bytes go to the host, which judges the type from them.
    expect(onPick.mock.calls[0][0].bytes).toEqual(new Uint8Array([1, 2, 3]))

    onPick.mockRejectedValueOnce(new Error("pick fail"))
    fireEvent.change(input, { target: { files: [file("b.png")] } })
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("pick fail"),
        "Couldn't change the thumbnail"
      )
    )

    rerender(
      <CreatorThumbnailField
        pending={{ bytes: new Uint8Array([1]), previewUrl: "blob:preview" }}
        onPick={onPick}
        onClear={onClear}
      />
    )
    await userEvent.click(screen.getByRole("button", { name: /Remove/i }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("clear fail"),
        "Couldn't change the thumbnail"
      )
    )

    fireEvent.change(input, { target: { files: null } })
    expect(onPick).toHaveBeenCalledTimes(2)

    onClear.mockRejectedValueOnce("plain")
    await userEvent.click(screen.getByRole("button", { name: /Remove/i }))
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("plain"),
        "Couldn't change the thumbnail"
      )
    )

    rerender(
      <CreatorThumbnailField
        savedPath="thumb.png"
        onPick={onPick}
        onClear={vi.fn()}
      />
    )
    expect(packThumbnailSrc).toHaveBeenCalledWith("thumb.png")
  })
})
