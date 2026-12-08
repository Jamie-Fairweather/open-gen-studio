import { beforeEach, describe, expect, it, vi } from "vitest"
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import {
  emptyStructuredFields,
  IMAGE_TO_PROMPT_MAX_IMAGES,
} from "@/lib/prompt-tools"

const isTauri = vi.fn(() => true)
const saveTempToolImage = vi.fn(async () => "/tmp/x.png")
const discardTempToolImage = vi.fn(async () => {})
const pasteToolImage = vi.fn(async (): Promise<string | null> => null)
const notifySuccess = vi.fn()

vi.mock("next/navigation", () => ({
  useRouter: () => ({ push: vi.fn() }),
}))

vi.mock("next/link", () => ({
  default: ({
    children,
    href,
    ...rest
  }: {
    children: React.ReactNode
    href: string
  }) => (
    <a href={href} {...rest}>
      {children}
    </a>
  ),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    isTauri: () => isTauri(),
    saveTempToolImage: (...a: Parameters<typeof saveTempToolImage>) =>
      saveTempToolImage(...a),
    discardTempToolImage: (...a: Parameters<typeof discardTempToolImage>) =>
      discardTempToolImage(...a),
    pasteToolImage: () => pasteToolImage(),
    gallerySrc: (p: string) => `asset://${p}`,
    listPromptToolsModels: vi.fn(async () => {
      const { makePromptToolsModels } = await import("@/test/fixtures")
      return makePromptToolsModels({ installed: ["qwen3.5-4b"] })
    }),
  })
})

vi.mock("@/lib/notify", () => ({
  notifySuccess: (...a: Parameters<typeof notifySuccess>) =>
    notifySuccess(...a),
  notifyError: vi.fn(),
  notifyInfo: vi.fn(),
  notify: vi.fn(),
}))

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => {
    const actual =
      await importOriginal<
        typeof import("@/components/studio/slices/session-persist")
      >()
    return { ...actual, bindSessionPersist: vi.fn() }
  }
)

import { useStudioStore } from "@/components/studio/store"
import { NO_GALLERY_PAGING } from "@/lib/gallery-pages"
import { expectNoAxeViolations } from "@/test/axe"
import { OPEN_SIZE_CAPS } from "@/test/fixtures"
import { ImageToPromptPanel } from "./image-to-prompt-panel"

describe("ImageToPromptPanel", () => {
  beforeEach(() => {
    isTauri.mockReturnValue(true)
    saveTempToolImage.mockReset().mockResolvedValue("/tmp/x.png")
    discardTempToolImage.mockReset().mockResolvedValue(undefined)
    pasteToolImage.mockReset().mockResolvedValue(null)
    notifySuccess.mockReset()
    const tip = useStudioStore.getState().imageToPrompt
    useStudioStore.setState({
      gallery: [
        {
          id: "g1",
          jobId: null,
          path: "/img.png",
          thumbnailPath: "/t.png",
          thumbnailRev: 0,
          metadataJson: "{}",
          createdAt: 0,
          favorite: false,
          category: "image" as const,
        },
        {
          id: "g2",
          jobId: null,
          path: "/vid.mp4",
          thumbnailPath: null,
          thumbnailRev: 0,
          metadataJson: "{}",
          createdAt: 0,
          favorite: false,
          category: "video",
        },
      ],
      imageToPrompt: {
        ...tip,
        imagePaths: [],
        imageMode: "common",
        format: "general",
        target: "auto",
        result: "",
        negative: null,
        fields: null,
        busy: false,
        status: null,
        error: null,
        jobId: null,
        galleryOpen: false,
        thinking: false,
      },
      downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
      detail: null,
      selectedId: null,
      blueprints: [],
    })
    useStudioStore.getState().setToolsHandoff({ imagePath: "/handoff.png" })
  })

  it("adds each upload, lets go of one when it is removed, and refuses other types", async () => {
    useStudioStore.getState().setToolsHandoff(null)
    render(<ImageToPromptPanel />)
    await waitFor(() => expect(screen.getByText(/Drop, paste/)).toBeTruthy())
    const input = document.querySelector(
      'input[type="file"]'
    ) as HTMLInputElement
    const png = new File(["x"], "a.png", { type: "image/png" })

    saveTempToolImage.mockResolvedValueOnce("C:/lib/prompt-tools/upload_1.png")
    await userEvent.upload(input, png)
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
        "C:/lib/prompt-tools/upload_1.png",
      ])
    )

    // A second upload joins the first; nothing is deleted.
    saveTempToolImage.mockResolvedValueOnce("C:/lib/prompt-tools/upload_2.png")
    await userEvent.upload(input, png)
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
        "C:/lib/prompt-tools/upload_1.png",
        "C:/lib/prompt-tools/upload_2.png",
      ])
    )
    expect(discardTempToolImage).not.toHaveBeenCalled()

    // Removing one deletes its copy and keeps the other.
    await userEvent.click(screen.getByLabelText("Remove image 1"))
    expect(discardTempToolImage).toHaveBeenCalledWith(
      "C:/lib/prompt-tools/upload_1.png"
    )
    await userEvent.click(screen.getByLabelText("Remove image"))
    expect(discardTempToolImage).toHaveBeenCalledWith(
      "C:/lib/prompt-tools/upload_2.png"
    )
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([])

    // A GIF (or anything but PNG, JPEG and WebP) is refused before it is saved.
    saveTempToolImage.mockClear()
    const dropZone = screen.getByText(/Drop, paste/).parentElement!
    fireEvent.drop(dropZone, {
      dataTransfer: {
        files: [new File(["x"], "a.gif", { type: "image/gif" })],
      },
    })
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.error).toMatch(
        /PNG, JPEG or WebP/
      )
    )
    expect(saveTempToolImage).not.toHaveBeenCalled()
  })

  it("keeps Auto and names the active Blueprint's arch on it", async () => {
    useStudioStore.getState().setToolsHandoff(null)
    useStudioStore.setState({
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        target: "auto",
        busy: false,
      },
      detail: {
        id: "bp1",
        name: "BP",
        category: "image",
        description: "",
        source: "official",
        runtime: "comfy",
        minimumVramGb: null,
        modelCount: 1,
        modelsReady: 1,
        controls: [],
        arch: "flux",
        sizeCaps: OPEN_SIZE_CAPS,
      },
      selectedId: "bp1",
      blueprints: [
        {
          id: "bp1",
          name: "BP",
          category: "image",
          description: "",
          arch: "flux",
          runtime: "comfy",
          source: "official",
          minimumVramGb: null,
          modelCount: 1,
          modelsReady: 1,
          totalSizeBytes: null,
          localSizeBytes: 0,
          dir: "/d",
          thumbnailPath: null,
        },
      ],
      studioTab: "image",
    })
    render(<ImageToPromptPanel />)
    // The host maps Auto to a target from the arch each run sends.
    expect(await screen.findByText(/Auto · Flux/)).toBeInTheDocument()
    expect(useStudioStore.getState().imageToPrompt.target).toBe("auto")
  })

  it("seeds handoff, gallery, paste tip, result edit", async () => {
    const user = userEvent.setup()
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: vi.fn(async () => {}) },
    })

    render(<ImageToPromptPanel />)
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
        "/handoff.png",
      ])
    )

    // Paste reads the clipboard through the host; an empty clipboard says so.
    pasteToolImage.mockResolvedValueOnce(null)
    await user.click(screen.getByRole("button", { name: /Paste/i }))
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.error).toMatch(
        /No image on the clipboard/
      )
    )

    await user.click(screen.getByRole("button", { name: /Gallery/i }))
    const thumbs = screen
      .getAllByRole("button")
      .filter((b) => b.querySelector("img"))
    expect(thumbs.length).toBeGreaterThan(0)
    // A gallery image joins the hand-off image; the picker stays open for more.
    await user.click(thumbs[0]!)
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
      "/handoff.png",
      "/img.png",
    ])
    expect(thumbs[0]).toHaveAttribute("aria-pressed", "true")

    await user.click(screen.getByLabelText("Remove image 2"))
    await user.click(screen.getByLabelText("Remove image"))
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([])

    act(() => useStudioStore.setState({ gallery: [] }))
    expect(screen.getByText(/No gallery images yet/)).toBeTruthy()

    useStudioStore.setState({
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        format: "structured",
        result: "Subject: s\nPose: facing left",
        fields: {
          ...emptyStructuredFields(),
          Subject: "s",
          Pose: "facing left",
        },
        galleryOpen: false,
      },
    })
    await waitFor(() => expect(screen.getByText("Subject")).toBeTruthy())
    expect(screen.getByText("Pose")).toBeTruthy()
    await user.type(screen.getByDisplayValue("s"), "x")
    expect(useStudioStore.getState().imageToPrompt.result).toBe(
      "Subject: sx\nPose: facing left"
    )

    useStudioStore.setState({
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        format: "general",
        fields: null,
        result: "plain",
      },
    })
    await waitFor(() => expect(screen.getByDisplayValue("plain")).toBeTruthy())
    fireEvent.change(screen.getByDisplayValue("plain"), {
      target: { value: "edited" },
    })
    expect(useStudioStore.getState().imageToPrompt.result).toBe("edited")

    await user.click(screen.getByRole("button", { name: /Upload/i }))
    await user.click(screen.getByRole("radio", { name: /JSON/i }))
    await user.click(screen.getByRole("radio", { name: /Flux/i }))

    const run = vi.fn(async () => {})
    const cancel = vi.fn(async () => {})
    useStudioStore.setState({
      runImageToPromptTool: run,
      cancelImageToPromptTool: cancel,
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        imagePaths: ["/x.png"],
        result: "out",
        busy: true,
        jobId: "job-tip",
        status: "Working",
      },
    } as never)
    await waitFor(() =>
      expect(screen.getByRole("button", { name: /Cancel/i })).toBeTruthy()
    )
    await user.click(screen.getByRole("button", { name: /Cancel/i }))
    expect(cancel).toHaveBeenCalled()

    useStudioStore.setState({
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        busy: false,
        result: "ready",
        imagePaths: ["/x.png"],
      },
    })
    await waitFor(() =>
      expect(screen.getByRole("button", { name: /^Generate$/i })).toBeEnabled()
    )
    await user.click(screen.getByRole("button", { name: /^Generate$/i }))
    expect(run).toHaveBeenCalled()
    await user.click(screen.getByRole("button", { name: /Use in Studio/i }))
  })

  it("upload requires tauri and drop/paste ingest", async () => {
    const user = userEvent.setup()
    useStudioStore.getState().setToolsHandoff(null)
    useStudioStore.setState({
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        imagePaths: [],
        error: null,
      },
    })
    render(<ImageToPromptPanel />)
    await waitFor(() => expect(screen.getByText(/Drop, paste/)).toBeTruthy())

    isTauri.mockReturnValue(false)
    const file = new File(["x"], "a.png", { type: "image/png" })
    const input = document.querySelector(
      'input[type="file"]'
    ) as HTMLInputElement
    await user.upload(input, file)
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.error).toMatch(/desktop/)
    )

    isTauri.mockReturnValue(true)
    useStudioStore.setState({
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        error: null,
        imagePaths: [],
      },
    })
    await waitFor(() => expect(screen.getByText(/Drop, paste/)).toBeTruthy())
    const dropZone = screen.getByText(/Drop, paste/).parentElement!
    fireEvent.dragOver(dropZone)
    saveTempToolImage.mockRejectedValueOnce(new Error("save fail"))
    fireEvent.drop(dropZone, {
      dataTransfer: { files: [file] },
    })
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.error).toBe("save fail")
    )

    saveTempToolImage.mockResolvedValueOnce("/tmp/ok.png")
    useStudioStore.setState({
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        error: null,
      },
    })
    fireEvent.drop(dropZone, {
      dataTransfer: { files: [file] },
    })
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
        "/tmp/ok.png",
      ])
    )

    const paste = new Event("paste", { bubbles: true, cancelable: true })
    Object.defineProperty(paste, "clipboardData", {
      value: {
        items: [{ type: "image/png", getAsFile: () => file }],
      },
    })
    window.dispatchEvent(paste)
  })

  /** The panel with no image picked yet and one gallery image, `/only-path.png`. */
  async function renderEmptyPanel() {
    useStudioStore.getState().setToolsHandoff(null)
    useStudioStore.setState({
      gallery: [
        {
          id: "g3",
          jobId: null,
          path: "/only-path.png",
          thumbnailPath: null,
          thumbnailRev: 0,
          metadataJson: "{}",
          createdAt: 0,
          favorite: false,
          category: "image" as const,
        },
      ],
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        imagePaths: [],
        busy: false,
        error: null,
        target: "auto",
      },
    })
    render(<ImageToPromptPanel />)
    await waitFor(() => expect(screen.getByText(/Drop, paste/)).toBeTruthy())
    return document.querySelector('input[type="file"]') as HTMLInputElement
  }

  /** Paste `clipboardData` on the window, as Ctrl+V does. */
  function pasteData(clipboardData: unknown) {
    const paste = new Event("paste", { bubbles: true, cancelable: true })
    Object.defineProperty(paste, "clipboardData", { value: clipboardData })
    window.dispatchEvent(paste)
  }

  it("an image without a file name is still used; the host tells its type from the bytes", async () => {
    const input = await renderEmptyPanel()
    saveTempToolImage.mockResolvedValueOnce("/tmp/jpeg.png")
    await userEvent.upload(input, new File(["x"], "", { type: "image/jpeg" }))
    await waitFor(() =>
      expect(saveTempToolImage).toHaveBeenCalledWith(expect.any(Uint8Array))
    )
  })

  it("an upload the host refuses shows why", async () => {
    const input = await renderEmptyPanel()
    saveTempToolImage.mockRejectedValueOnce("upload str")
    await userEvent.upload(
      input,
      new File(["x"], "a.png", { type: "image/png" })
    )
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.error).toBe("upload str")
    )
  })

  it("a dropped file that isn't an image is refused with a reason", async () => {
    await renderEmptyPanel()
    const dropZone =
      screen.getByText(/Drop, paste/).parentElement!.parentElement!
    fireEvent.drop(dropZone, {
      dataTransfer: {
        files: [new File(["x"], "doc.txt", { type: "text/plain" })],
      },
    })
    expect(useStudioStore.getState().imageToPrompt.error).toBeTruthy()
    expect(saveTempToolImage).not.toHaveBeenCalled()
  })

  it("a paste with no image in it changes nothing", async () => {
    await renderEmptyPanel()
    pasteData({ items: [] })
    pasteData(null)
    pasteData({ items: [{ type: "text/plain", getAsFile: () => null }] })
    expect(saveTempToolImage).not.toHaveBeenCalled()
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([])
    expect(useStudioStore.getState().imageToPrompt.error).toBeNull()
  })

  it("an image from the gallery can be the source", async () => {
    await renderEmptyPanel()
    await userEvent.click(screen.getByRole("button", { name: /Gallery/i }))
    const galleryBtn = screen
      .getAllByRole("button")
      .find((b) => b.querySelector('img[src="asset:///only-path.png"]'))
    expect(galleryBtn).toBeTruthy()
    await userEvent.click(galleryBtn!)
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
      "/only-path.png",
    ])
  })

  it("structured results show every field, even an empty one", async () => {
    await renderEmptyPanel()
    for (const format of ["json", "graphicDesign"] as const) {
      act(() => {
        useStudioStore.setState({
          imageToPrompt: {
            ...useStudioStore.getState().imageToPrompt,
            format,
            fields: { ...emptyStructuredFields(), Subject: "" },
            result: "seed",
            busy: false,
          },
        })
      })
      await waitFor(() => expect(screen.getByText("Subject")).toBeTruthy())
    }
  })

  it("keeps the image while a run is active: drop, paste, handoff and late uploads are refused", async () => {
    useStudioStore.getState().setToolsHandoff(null)
    render(<ImageToPromptPanel />)
    await waitFor(() => expect(screen.getByText(/Drop, paste/)).toBeTruthy())
    const input = document.querySelector(
      'input[type="file"]'
    ) as HTMLInputElement

    // An upload that is still being saved when the run starts.
    let finishSave!: (path: string) => void
    saveTempToolImage.mockImplementationOnce(
      () => new Promise<string>((res) => (finishSave = res))
    )
    await userEvent.upload(
      input,
      new File(["x"], "a.png", { type: "image/png" })
    )
    useStudioStore.setState({
      imageToPrompt: {
        ...useStudioStore.getState().imageToPrompt,
        imagePaths: ["/running.png"],
        busy: true,
        jobId: "tip-run",
      },
    })
    finishSave("C:/lib/prompt-tools/upload_late.png")
    // The run keeps its image; the late copy is let go.
    await waitFor(() =>
      expect(discardTempToolImage).toHaveBeenCalledWith(
        "C:/lib/prompt-tools/upload_late.png"
      )
    )
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
      "/running.png",
    ])

    saveTempToolImage.mockClear()
    const dropZone = screen.getByTestId("image-drop-zone")
    fireEvent.dragOver(dropZone)
    expect(screen.getByRole("status").textContent).toMatch(
      /Wait for the run to finish/
    )
    fireEvent.drop(dropZone, {
      dataTransfer: {
        files: [new File(["x"], "b.png", { type: "image/png" })],
      },
    })
    const paste = new Event("paste", { bubbles: true, cancelable: true })
    Object.defineProperty(paste, "clipboardData", {
      value: {
        items: [
          {
            type: "image/png",
            getAsFile: () => new File(["x"], "c.png", { type: "image/png" }),
          },
        ],
      },
    })
    window.dispatchEvent(paste)
    expect(paste.defaultPrevented).toBe(false)
    expect(saveTempToolImage).not.toHaveBeenCalled()
    expect(useStudioStore.getState().setImageToPromptImage("/other.png")).toBe(
      false
    )
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
      "/running.png",
    ])
    expect(screen.getByRole("button", { name: /Paste/i })).toBeDisabled()
    expect(screen.getByRole("button", { name: /Upload/i })).toBeDisabled()
  })

  it("Paste reads the clipboard image through the host", async () => {
    useStudioStore.getState().setToolsHandoff(null)
    pasteToolImage.mockResolvedValueOnce("C:/lib/prompt-tools/upload_p.png")
    render(<ImageToPromptPanel />)
    await waitFor(() => expect(screen.getByText(/Drop, paste/)).toBeTruthy())
    await userEvent.click(screen.getByRole("button", { name: /Paste/i }))
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
        "C:/lib/prompt-tools/upload_p.png",
      ])
    )
    expect(saveTempToolImage).not.toHaveBeenCalled()

    // A copied file the host can't use: its reason shows.
    pasteToolImage.mockRejectedValueOnce(
      new Error("That file isn't a PNG, JPEG or WebP image. Use one of those.")
    )
    await userEvent.click(screen.getByRole("button", { name: /Paste/i }))
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.error).toMatch(
        /isn't a PNG, JPEG or WebP/
      )
    )
  })

  it("refuses HEIC, other files and huge images up front, with the reason", async () => {
    useStudioStore.getState().setToolsHandoff(null)
    render(<ImageToPromptPanel />)
    await waitFor(() => expect(screen.getByText(/Drop, paste/)).toBeTruthy())
    const dropZone = screen.getByTestId("image-drop-zone")
    const drop = (file: File) =>
      fireEvent.drop(dropZone, { dataTransfer: { files: [file] } })
    const error = () => useStudioStore.getState().imageToPrompt.error

    drop(new File(["x"], "IMG_1.HEIC", { type: "image/heic" }))
    await waitFor(() =>
      expect(error()).toBe(
        "HEIC images can't be used here. Use a PNG, JPEG or WebP image."
      )
    )
    drop(new File(["x"], "pic.bmp", { type: "image/bmp" }))
    await waitFor(() => expect(error()).toMatch(/^BMP images/))
    drop(new File(["x"], "notes.pdf", { type: "application/pdf" }))
    await waitFor(() => expect(error()).toMatch(/isn't an image/))
    const huge = new File(["x"], "huge.png", { type: "image/png" })
    Object.defineProperty(huge, "size", { value: 51 * 1024 * 1024 })
    drop(huge)
    await waitFor(() => expect(error()).toMatch(/Use one under 50 MB/))
    expect(saveTempToolImage).not.toHaveBeenCalled()

    // A file with no type is judged by the host from its bytes.
    drop(new File(["x"], "photo", { type: "" }))
    await waitFor(() => expect(saveTempToolImage).toHaveBeenCalledTimes(1))
  })

  it("shows where a drop will land", async () => {
    useStudioStore.getState().setToolsHandoff(null)
    render(<ImageToPromptPanel />)
    await waitFor(() => expect(screen.getByText(/Drop, paste/)).toBeTruthy())
    const dropZone = screen.getByTestId("image-drop-zone")
    expect(screen.queryByRole("status")).toBeNull()
    fireEvent.dragEnter(dropZone)
    expect(screen.getByRole("status").textContent).toBe(
      "Drop to use this image"
    )
    fireEvent.dragLeave(dropZone, { relatedTarget: document.body })
    expect(screen.queryByRole("status")).toBeNull()
  })

  it("the gallery picker pages past the first 24 images", async () => {
    useStudioStore.getState().setToolsHandoff(null)
    const item = (n: number) => ({
      id: `g${n}`,
      jobId: null,
      path: `/img-${n}.png`,
      thumbnailPath: null,
      thumbnailRev: 0,
      metadataJson: "{}",
      createdAt: n,
      favorite: false,
      category: "image" as const,
    })
    const loadMoreGallery = vi.fn(async () => {
      useStudioStore.setState({
        gallery: Array.from({ length: 60 }, (_, n) => item(n)),
        galleryPaging: NO_GALLERY_PAGING,
      })
      return true
    })
    useStudioStore.setState({
      gallery: Array.from({ length: 30 }, (_, n) => item(n)),
      galleryPaging: {
        ...NO_GALLERY_PAGING,
        image: { next: { at: 1, seq: 1 }, unloaded: 30 },
      },
      loadMoreGallery,
    })
    render(<ImageToPromptPanel />)
    await userEvent.click(screen.getByRole("button", { name: /Gallery/i }))
    const tiles = () =>
      screen.getAllByRole("button").filter((b) => b.querySelector("img"))
    expect(tiles()).toHaveLength(24)

    await userEvent.click(screen.getByRole("button", { name: /Show more/i }))
    await waitFor(() => expect(tiles()).toHaveLength(48))
    // 30 loaded were fewer than 48: the next host page was fetched.
    expect(loadMoreGallery).toHaveBeenCalledTimes(1)

    await userEvent.click(screen.getByRole("button", { name: /Show more/i }))
    await waitFor(() => expect(tiles()).toHaveLength(60))
    expect(screen.queryByRole("button", { name: /Show more/i })).toBeNull()
  })

  it("takes several images at once from upload, drop and paste, in order", async () => {
    const input = await renderEmptyPanel()
    const file = (name: string) => new File(["x"], name, { type: "image/png" })
    saveTempToolImage
      .mockResolvedValueOnce("/up/upload_a.png")
      .mockResolvedValueOnce("/up/upload_b.png")
    await userEvent.upload(input, [file("a.png"), file("b.png")])
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
        "/up/upload_a.png",
        "/up/upload_b.png",
      ])
    )
    expect(input.multiple).toBe(true)

    saveTempToolImage
      .mockResolvedValueOnce("/up/upload_c.png")
      .mockResolvedValueOnce("/up/upload_d.png")
    fireEvent.drop(screen.getByTestId("image-drop-zone"), {
      dataTransfer: { files: [file("c.png"), file("d.png")] },
    })
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toHaveLength(4)
    )

    saveTempToolImage.mockResolvedValueOnce("/up/upload_e.png")
    pasteData({
      items: [
        { type: "text/plain", getAsFile: () => null },
        { type: "image/png", getAsFile: () => file("e.png") },
      ],
    })
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
        "/up/upload_a.png",
        "/up/upload_b.png",
        "/up/upload_c.png",
        "/up/upload_d.png",
        "/up/upload_e.png",
      ])
    )
    expect(screen.getByText("5 of 6 images")).toBeInTheDocument()
  })

  it("saves only as many images as there is room for, and says the rest were left out", async () => {
    const input = await renderEmptyPanel()
    act(() => {
      useStudioStore.getState().addImageToPromptImages(["/g/1.png", "/g/2.png"])
    })
    let n = 0
    saveTempToolImage.mockImplementation(async () => `/up/upload_${++n}.png`)
    const files = Array.from(
      { length: 6 },
      (_, i) => new File(["x"], `${i}.png`, { type: "image/png" })
    )
    await userEvent.upload(input, files)
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toHaveLength(
        IMAGE_TO_PROMPT_MAX_IMAGES
      )
    )
    // Four slots were free: only four were saved, so no upload is left behind.
    expect(saveTempToolImage).toHaveBeenCalledTimes(4)
    expect(useStudioStore.getState().imageToPrompt.error).toBe(
      "Image to Prompt takes up to 6 images. The rest were left out."
    )

    // Full: nothing more is saved, Paste and Upload wait, and a drop says why.
    saveTempToolImage.mockClear()
    fireEvent.drop(screen.getByTestId("image-drop-zone"), {
      dataTransfer: { files: [files[0]!] },
    })
    expect(saveTempToolImage).not.toHaveBeenCalled()
    expect(useStudioStore.getState().imageToPrompt.error).toMatch(
      /Remove one to add another/
    )
    expect(screen.getByRole("button", { name: /Paste/i })).toBeDisabled()
    expect(screen.getByRole("button", { name: /Upload/i })).toBeDisabled()
    fireEvent.dragEnter(screen.getByTestId("image-drop-zone"))
    expect(screen.getByRole("status").textContent).toMatch(
      /takes up to 6 images/
    )
  })

  it("saves the usable files of a drop and names the one it refused", async () => {
    await renderEmptyPanel()
    saveTempToolImage.mockResolvedValueOnce("/up/upload_ok.png")
    fireEvent.drop(screen.getByTestId("image-drop-zone"), {
      dataTransfer: {
        files: [
          new File(["x"], "IMG.HEIC", { type: "image/heic" }),
          new File(["x"], "ok.png", { type: "image/png" }),
        ],
      },
    })
    await waitFor(() =>
      expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
        "/up/upload_ok.png",
      ])
    )
    expect(saveTempToolImage).toHaveBeenCalledTimes(1)
    expect(useStudioStore.getState().imageToPrompt.error).toMatch(/^HEIC/)
  })

  it("shows several images as a strip with a remove button each, and a mode choice", async () => {
    const user = userEvent.setup()
    await renderEmptyPanel()
    // One image: no mode to pick, Format and Target as today.
    act(() => {
      useStudioStore.getState().addImageToPromptImages(["/g/a.png"])
    })
    expect(screen.getByRole("img", { name: "Reference" })).toBeInTheDocument()
    expect(screen.queryByText("With several images")).toBeNull()

    act(() => {
      useStudioStore.getState().addImageToPromptImages(["/g/b.png", "/g/c.png"])
    })
    const strip = screen.getByRole("list", { name: "Images" })
    expect(strip.querySelectorAll("img")).toHaveLength(3)
    expect(
      screen.getByRole("img", { name: "Reference 3" }).getAttribute("src")
    ).toBe("asset:///g/c.png")
    for (const n of [1, 2, 3]) {
      expect(screen.getByLabelText(`Remove image ${n}`)).toBeEnabled()
    }
    await expectNoAxeViolations()

    // The modes, Common style first; each says what it writes.
    const common = screen.getByRole("radio", { name: "Common style" })
    expect(common).toHaveAttribute("aria-checked", "true")
    expect(screen.getByText("One prompt for the look they share.")).toBeTruthy()
    await user.click(screen.getByRole("radio", { name: "Describe each" }))
    expect(useStudioStore.getState().imageToPrompt.imageMode).toBe("each")
    expect(screen.getByText("Format")).toBeTruthy()

    // A list of differences has no format or target.
    await user.click(screen.getByRole("radio", { name: "What's different" }))
    expect(useStudioStore.getState().imageToPrompt.imageMode).toBe("difference")
    expect(screen.queryByText("Format")).toBeNull()
    expect(screen.queryByText("Target")).toBeNull()

    // Removing down to one image hides the choice again.
    await user.click(screen.getByLabelText("Remove image 3"))
    await user.click(screen.getByLabelText("Remove image 2"))
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual([
      "/g/a.png",
    ])
    expect(screen.queryByText("With several images")).toBeNull()
    expect(screen.getByText("Format")).toBeTruthy()

    // While a run reads the images, nothing can be removed or switched.
    act(() => {
      useStudioStore.getState().addImageToPromptImages(["/g/b.png"])
      useStudioStore.setState({
        imageToPrompt: {
          ...useStudioStore.getState().imageToPrompt,
          busy: true,
          jobId: "tip-set",
        },
      })
    })
    expect(screen.getByLabelText("Remove image 1")).toBeDisabled()
    expect(screen.getByRole("radio", { name: "Describe each" })).toBeDisabled()
  })

  it("the gallery picker adds and removes images, and stops at the cap", async () => {
    const user = userEvent.setup()
    useStudioStore.getState().setToolsHandoff(null)
    const item = (n: number) => ({
      id: `g${n}`,
      jobId: null,
      path: `/img-${n}.png`,
      thumbnailPath: null,
      thumbnailRev: 0,
      metadataJson: "{}",
      createdAt: n,
      favorite: false,
      category: "image" as const,
    })
    useStudioStore.setState({
      gallery: Array.from({ length: 8 }, (_, n) => item(n)),
      galleryPaging: NO_GALLERY_PAGING,
    })
    render(<ImageToPromptPanel />)
    await user.click(screen.getByRole("button", { name: /Gallery/i }))
    const tile = (n: number) =>
      screen.getByRole("button", { name: `Gallery image ${n + 1}` })
    for (let n = 0; n < 6; n++) await user.click(tile(n))
    expect(useStudioStore.getState().imageToPrompt.imagePaths).toEqual(
      Array.from({ length: 6 }, (_, n) => `/img-${n}.png`)
    )
    // Full: the others wait, the picked ones can still be taken out.
    expect(tile(6)).toBeDisabled()
    expect(tile(2)).toHaveAttribute("aria-pressed", "true")
    await user.click(tile(2))
    expect(tile(2)).toHaveAttribute("aria-pressed", "false")
    expect(useStudioStore.getState().imageToPrompt.imagePaths).not.toContain(
      "/img-2.png"
    )
    expect(tile(6)).toBeEnabled()
    // Let go like any image; the host only ever deletes its own uploads.
    expect(discardTempToolImage).toHaveBeenCalledWith("/img-2.png")
  })

  it("has a Think first switch, off by default, kept on the tool and locked while it runs", async () => {
    const user = userEvent.setup()
    render(<ImageToPromptPanel />)
    const think = await screen.findByRole("switch", { name: "Think first" })
    expect(think).toHaveAttribute("aria-checked", "false")
    expect(think).toHaveAccessibleDescription(
      "Slower; reasons before answering. Can help with complex images."
    )
    await user.click(think)
    expect(useStudioStore.getState().imageToPrompt.thinking).toBe(true)
    expect(think).toHaveAttribute("aria-checked", "true")

    act(() => {
      useStudioStore.setState({
        imageToPrompt: {
          ...useStudioStore.getState().imageToPrompt,
          busy: true,
          jobId: "tip-think",
          status: "Thinking before answering…",
        },
      })
    })
    // The progress line says the model is thinking; the switch waits for the run.
    expect(screen.getByText("Thinking before answering…")).toBeTruthy()
    expect(screen.getByRole("switch", { name: "Think first" })).toHaveAttribute(
      "aria-disabled",
      "true"
    )
  })
})
