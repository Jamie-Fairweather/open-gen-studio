/** @vitest-environment jsdom */
import { act } from "react"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { HfAccess } from "@/lib/host"
import type { HostFns } from "@/test/mocks/host"

/** Whether a Hugging Face token is saved, as the host reports it. */
let hfToken = false
/** What Hugging Face answers for every gated file. */
let access: HfAccess = "termsNotAccepted"

const host = vi.hoisted(() => ({
  ensureDownload: vi.fn<HostFns["ensureDownload"]>(async () => ({
    status: "queued",
    jobId: "d1",
    message: null,
  })),
  // Implementations set in beforeEach (they read the test's token and access).
  providerTokenStatus: vi.fn<HostFns["providerTokenStatus"]>(),
  setProviderToken: vi.fn<HostFns["setProviderToken"]>(),
  checkHfAccess: vi.fn<HostFns["checkHfAccess"]>(),
  getBlueprint: vi.fn<HostFns["getBlueprint"]>(),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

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

import { EMPTY_DOWNLOAD_SNAPSHOT } from "@/components/studio/slices/downloads"
import { InstallGateDialogs } from "@/components/studio/install-gate-dialogs"
import { useStudioStore } from "@/components/studio/store"
import { pictureHandles } from "@/lib/chat/picture-handles"
import type {
  ChatMessageView,
  ChatPart,
  DownloadSpec,
  InstallModelPart,
} from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import {
  makeBlueprint,
  makeBlueprintDetail,
  makeChatMessageView,
  makeChatThread,
  makeChatThreadView,
  makeControlModel,
  makeDownloadJob,
  makeLicense,
  makeProviderTokenStatus,
  makeUpscaler,
} from "@/test/fixtures"
import { Message } from "./message"

const initial = useStudioStore.getState()

const GATED_FILE =
  "https://huggingface.co/black-forest-labs/FLUX.2-klein-4b-fp8/resolve/main/flux-2-klein-4b-fp8.safetensors"

beforeEach(() => {
  hfToken = false
  access = "termsNotAccepted"
  host.providerTokenStatus.mockImplementation(async () =>
    makeProviderTokenStatus({ huggingface: hfToken })
  )
  host.setProviderToken.mockImplementation(async () => {
    hfToken = true
    return "verified"
  })
  host.checkHfAccess.mockImplementation(async (urls) => urls.map(() => access))
  host.getBlueprint.mockImplementation(async (id: string) =>
    makeBlueprintDetail({
      id,
      models: [
        {
          filename: "flux-2-klein-4b-fp8.safetensors",
          path: "diffusion_models",
          ready: false,
          gated: true,
          url: GATED_FILE,
        },
      ],
    })
  )
})

afterEach(() => {
  useStudioStore.setState(initial, true)
  vi.clearAllMocks()
})

/** A reply whose tool found `install` missing: its call, its result, the card, a line. */
function replyNeeding(install: ChatPart, text: string): ChatMessageView {
  const parts: ChatPart[] = [
    {
      type: "reply",
      text: "On it.",
      reasoning: null,
      call: { name: "remove_background", arguments: [["image", "img_1"]] },
      echo: "",
    },
    {
      type: "toolResult",
      tool: "remove_background",
      blueprintId: null,
      ok: false,
      images: [],
      response: '{"ok":false,"error":"Missing.","needs_model":"Model"}',
    },
    install,
    { type: "reply", text, reasoning: null, call: null, echo: "" },
  ]
  return makeChatMessageView({
    id: "r1",
    content: text,
    partsJson: JSON.stringify(parts),
  })
}

/** The `installModel` part for `install`. */
function needs(install: InstallModelPart): ChatPart {
  return { type: "installModel", ...install }
}

/** Show `reply` in thread `t1`, with the store-wired token and licence dialogs. */
function renderReply(reply: ChatMessageView) {
  useStudioStore.setState({
    activeChatThreadId: "t1",
    chatThreadView: makeChatThreadView(makeChatThread({ id: "t1" }), [reply]),
  })
  return render(
    <main>
      <Message view={reply} handles={pictureHandles([reply])} />
      <InstallGateDialogs />
    </main>
  )
}

/** The queue running the install of `spec`, `downloaded` of `total` bytes in. */
function installing(spec: DownloadSpec, downloaded: number, total: number) {
  act(() => {
    useStudioStore.setState({
      downloadSnapshot: {
        ...EMPTY_DOWNLOAD_SNAPSHOT,
        active: makeDownloadJob({
          spec,
          status: "running",
          downloaded,
          total,
        }),
      },
    })
  })
}

/** The Catalog rows the host was asked to install, in order. */
function installed() {
  return host.ensureDownload.mock.calls.map(([spec]) => spec)
}

const SEGMENTATION = makeControlModel({
  id: "wevisone-vl-4b",
  name: "WeVisOne-VL 4B",
  kind: "segmentation",
  family: null,
  controlTypes: [],
  filename: null,
  ready: false,
})

describe("install model card", () => {
  it("installs the segmentation model remove_background needs, with progress", async () => {
    useStudioStore.setState({ controlModelsCatalog: [SEGMENTATION] })
    const line =
      "Removing the background needs a model first. Install it below, then ask again."
    renderReply(
      replyNeeding(
        needs({
          kind: "control-model",
          id: "wevisone-vl-4b",
          name: "WeVisOne-VL 4B",
          sizeBytes: null,
          purpose: "removeBackground",
        }),
        line
      )
    )
    const card = screen.getByRole("group", { name: "Install a model" })
    expect(card).toHaveTextContent(
      "Removing the background needs a model first. Install WeVisOne-VL 4B, then ask again."
    )
    // The agent's own short line stays as the reply.
    expect(screen.getByText(line)).toBeInTheDocument()
    await expectNoAxeViolations()

    await userEvent.click(
      within(card).getByRole("button", { name: "Install WeVisOne-VL 4B" })
    )
    await waitFor(() =>
      expect(installed()).toEqual([
        { kind: "control-model", id: "wevisone-vl-4b" },
      ])
    )
    await waitFor(() =>
      expect(
        within(card).getByRole("button", { name: "Installing…" })
      ).toBeDisabled()
    )

    installing({ kind: "control-model", id: "wevisone-vl-4b" }, 42, 100)
    expect(
      within(card).getByRole("progressbar", {
        name: "Installing WeVisOne-VL 4B",
      })
    ).toBeInTheDocument()
    expect(card).toHaveTextContent("Installing… 42%")

    // Installed: the user asks again.
    act(() => {
      useStudioStore.setState({
        controlModelsCatalog: [{ ...SEGMENTATION, ready: true }],
        downloadSnapshot: EMPTY_DOWNLOAD_SNAPSHOT,
      })
    })
    expect(card).toHaveTextContent("WeVisOne-VL 4B is installed. Ask again.")
    expect(within(card).queryByRole("button")).not.toBeInTheDocument()
    expect(within(card).queryByRole("progressbar")).not.toBeInTheDocument()
  })

  it("installs the upscaler an upscale needs", async () => {
    useStudioStore.setState({ upscaleModels: [makeUpscaler({ ready: false })] })
    renderReply(
      replyNeeding(
        needs({
          kind: "upscale",
          id: "4x-nomos2-hq-dat2",
          name: "4x Nomos2 HQ DAT2",
          sizeBytes: null,
          purpose: "upscale",
        }),
        "Making a picture bigger needs a model first."
      )
    )
    const card = screen.getByRole("group", { name: "Install a model" })
    // The catalog's name for it, now.
    expect(card).toHaveTextContent(
      "Making a picture bigger needs an upscaler. Install Nomos2, then ask again."
    )
    await userEvent.click(
      within(card).getByRole("button", { name: "Install Nomos2" })
    )
    expect(installed()).toEqual([{ kind: "upscale", id: "4x-nomos2-hq-dat2" }])
    await waitFor(() =>
      expect(
        within(card).getByRole("button", { name: "Installing…" })
      ).toBeDisabled()
    )
    installing({ kind: "upscale", id: "4x-nomos2-hq-dat2" }, 10, 40)
    expect(card).toHaveTextContent("Installing… 25%")

    // Installed anywhere (here, as from Image mode), the card says so.
    act(() => {
      useStudioStore.setState({
        upscaleModels: [makeUpscaler({ ready: true })],
        downloadSnapshot: EMPTY_DOWNLOAD_SNAPSHOT,
      })
    })
    expect(card).toHaveTextContent("Nomos2 is installed. Ask again.")
  })

  it("asks for the token and the licence before installing a gated Blueprint", async () => {
    const user = userEvent.setup()
    const klein = makeBlueprint({
      id: "flux2-klein-4b",
      name: "Flux.2 [klein] 4B",
      arch: "flux2",
      requiresHfToken: true,
      modelCount: 2,
      modelsReady: 0,
      totalSizeBytes: 7_750_000_000,
      license: makeLicense(),
    })
    useStudioStore.setState({ blueprints: [klein] })
    renderReply(
      replyNeeding(
        needs({
          kind: "blueprint",
          id: "flux2-klein-4b",
          name: "Flux.2 [klein] 4B",
          sizeBytes: null,
          purpose: "edit",
        }),
        "Editing pictures needs a model first. Install it below, then ask again."
      )
    )
    const card = screen.getByRole("group", { name: "Install a model" })
    expect(card).toHaveTextContent(
      "Editing pictures needs a Blueprint that can edit. Install Flux.2 [klein] 4B, then ask again."
    )
    // Its licence and download size, from the Catalog.
    expect(
      within(card).getByRole("button", { name: "Open the Apache-2.0 license" })
    ).toBeInTheDocument()
    expect(card).toHaveTextContent("7.22 GB")

    await user.click(
      within(card).getByRole("button", { name: "Install Flux.2 [klein] 4B" })
    )
    // No token yet: the Hugging Face token dialog asks first, and nothing downloads.
    const tokenDialog = await screen.findByRole("dialog", {
      name: "Hugging Face token required",
    })
    expect(installed()).toEqual([])
    await user.type(within(tokenDialog).getByPlaceholderText("hf_…"), "hf_new")
    await user.click(
      within(tokenDialog).getByRole("button", { name: "Save & download" })
    )
    expect(host.setProviderToken).toHaveBeenCalledWith("huggingFace", "hf_new")

    // Then the licence: Hugging Face says it isn't accepted yet.
    const terms = await screen.findByRole("button", {
      name: /I've accepted - continue/i,
    })
    expect(installed()).toEqual([])
    access = "granted"
    await user.click(terms)
    await waitFor(() =>
      expect(installed()).toEqual([{ kind: "blueprint", id: "flux2-klein-4b" }])
    )

    installing({ kind: "blueprint", id: "flux2-klein-4b" }, 3, 4)
    expect(
      within(card).getByRole("button", { name: "Installing…" })
    ).toBeDisabled()
    expect(card).toHaveTextContent("Installing… 75%")

    act(() => {
      useStudioStore.setState({
        blueprints: [{ ...klein, modelsReady: 2 }],
        downloadSnapshot: EMPTY_DOWNLOAD_SNAPSHOT,
      })
    })
    expect(card).toHaveTextContent("Flux.2 [klein] 4B is installed. Ask again.")
  })

  it("shows a waiting or paused install from Downloads", () => {
    useStudioStore.setState({ controlModelsCatalog: [SEGMENTATION] })
    const spec: DownloadSpec = { kind: "control-model", id: "wevisone-vl-4b" }
    useStudioStore.setState({
      downloadSnapshot: {
        ...EMPTY_DOWNLOAD_SNAPSHOT,
        queued: [makeDownloadJob({ spec, status: "queued" })],
      },
    })
    renderReply(
      replyNeeding(
        needs({
          kind: "control-model",
          id: "wevisone-vl-4b",
          name: "WeVisOne-VL 4B",
          sizeBytes: null,
          purpose: "selectArea",
        }),
        "Finding the area needs a model first."
      )
    )
    const card = screen.getByRole("group", { name: "Install a model" })
    expect(card).toHaveTextContent(
      "Finding the area to repaint needs a model first."
    )
    expect(
      within(card).getByRole("button", { name: "Installing…" })
    ).toBeDisabled()
    expect(card).toHaveTextContent("Waiting to start…")
    act(() => {
      useStudioStore.setState({
        downloadSnapshot: {
          ...EMPTY_DOWNLOAD_SNAPSHOT,
          paused: [makeDownloadJob({ spec, status: "paused" })],
        },
      })
    })
    expect(card).toHaveTextContent("Paused in Downloads.")
  })

  it("still shows the upscaler card a reply saved before #476 names", async () => {
    useStudioStore.setState({ upscaleModels: [] })
    renderReply(
      replyNeeding(
        {
          type: "installUpscaler",
          modelId: "4x-nomos2-hq-dat2",
          name: "4x Nomos2 HQ DAT2",
        },
        "Install it below and ask again."
      )
    )
    const card = screen.getByRole("group", { name: "Install a model" })
    expect(card).toHaveTextContent(
      "Making a picture bigger needs an upscaler. Install 4x Nomos2 HQ DAT2, then ask again."
    )
    await userEvent.click(
      within(card).getByRole("button", { name: "Install 4x Nomos2 HQ DAT2" })
    )
    expect(installed()).toEqual([{ kind: "upscale", id: "4x-nomos2-hq-dat2" }])
  })

  it("shows nothing for a reply that names no model", () => {
    renderReply(makeChatMessageView({ id: "r2", content: "Here it is." }))
    expect(
      screen.queryByRole("group", { name: "Install a model" })
    ).not.toBeInTheDocument()
  })
})
