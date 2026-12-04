/** @vitest-environment jsdom */
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { HostFns } from "@/test/mocks/host"
import type { StorageReport } from "@/lib/host"

const GB = 1024 ** 3

function report(overrides: Partial<StorageReport> = {}): StorageReport {
  return {
    libraryPath: "C:/Users/test/AppData/Local/Open Gen Studio",
    categories: [
      { kind: "models", bytes: 40 * GB },
      { kind: "runtime", bytes: 8 * GB },
      { kind: "gallery", bytes: 1 * GB },
      { kind: "uploads", bytes: 0 },
    ],
    totalBytes: 49 * GB,
    cleanups: [
      {
        kind: "orphanedModels",
        bytes: 12 * GB,
        items: ["unet/old.safetensors", "vae/old.safetensors"],
      },
      { kind: "uploads", bytes: 2048, items: ["upload_1.png"] },
    ],
    extras: [],
    dataLocations: [
      "C:/Users/test/AppData/Local/Open Gen Studio",
      "C:/Users/test/AppData/Roaming/Open Gen Studio",
    ],
    ...overrides,
  }
}

const host = vi.hoisted(() => ({
  isTauri: vi.fn(() => true),
  getStorageReport: vi.fn<HostFns["getStorageReport"]>(),
  cleanStorage: vi.fn<HostFns["cleanStorage"]>(),
  removeAllAppData: vi.fn<HostFns["removeAllAppData"]>(),
  uninstallCatalogRow: vi.fn<HostFns["uninstallCatalogRow"]>(),
}))

const notify = vi.hoisted(() => ({
  notifySuccess: vi.fn(),
  notifyWarning: vi.fn(),
  notifyHostError: vi.fn(),
}))

vi.mock("@/lib/host", () => ({
  isTauri: () => host.isTauri(),
  getStorageReport: () => host.getStorageReport(),
  cleanStorage: (...a: Parameters<HostFns["cleanStorage"]>) =>
    host.cleanStorage(...a),
  removeAllAppData: () => host.removeAllAppData(),
  uninstallCatalogRow: (...a: Parameters<HostFns["uninstallCatalogRow"]>) =>
    host.uninstallCatalogRow(...a),
}))

vi.mock("@/lib/notify", () => ({
  notifySuccess: (...a: unknown[]) => notify.notifySuccess(...a),
  notifyWarning: (...a: unknown[]) => notify.notifyWarning(...a),
}))

vi.mock("@/lib/host-error", () => ({
  notifyHostError: (...a: unknown[]) => notify.notifyHostError(...a),
}))

import { SettingsStorageCard } from "./settings-storage-card"

describe("SettingsStorageCard", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    host.isTauri.mockReturnValue(true)
    host.getStorageReport.mockResolvedValue(report())
    host.cleanStorage.mockResolvedValue({
      removed: 2,
      freedBytes: 12 * GB,
      failed: [],
    })
    host.removeAllAppData.mockResolvedValue(undefined)
    host.uninstallCatalogRow.mockResolvedValue({
      removed: 1,
      kept: 0,
      skipped: 0,
      failed: [],
    })
  })

  const EXTRAS: StorageReport["extras"] = [
    {
      spec: { kind: "upscale", id: "4x-ultrasharp" },
      name: "4x UltraSharp",
      bytes: 64 * 1024 ** 2,
    },
    {
      spec: { kind: "prompt-tools", provider: "qwenvl" },
      name: "Prompt Tools (Qwen3-VL-8B)",
      bytes: 17 * GB,
    },
  ]

  it("lists upscalers and Prompt Tools, and uninstalls one after asking", async () => {
    host.getStorageReport.mockResolvedValue(report({ extras: EXTRAS }))
    const onExtraUninstalled = vi.fn()
    render(<SettingsStorageCard onExtraUninstalled={onExtraUninstalled} />)
    const list = await screen.findByRole("list", {
      name: "Upscalers and Prompt Tools",
    })
    expect(within(list).getByText("4x UltraSharp")).toBeTruthy()
    expect(within(list).getByText("· 17.00 GB")).toBeTruthy()

    await userEvent.click(
      screen.getByRole("button", {
        name: "Uninstall Prompt Tools (Qwen3-VL-8B)",
      })
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(
      within(dialog).getByText("Uninstall Prompt Tools (Qwen3-VL-8B)?")
    ).toBeTruthy()
    expect(host.uninstallCatalogRow).not.toHaveBeenCalled()
    // Once it is gone the view no longer lists it.
    host.getStorageReport.mockResolvedValue(
      report({ extras: EXTRAS.slice(0, 1) })
    )
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Uninstall" })
    )

    await waitFor(() =>
      expect(host.uninstallCatalogRow).toHaveBeenCalledWith({
        kind: "prompt-tools",
        provider: "qwenvl",
      })
    )
    await waitFor(() =>
      expect(notify.notifySuccess).toHaveBeenCalledWith(
        "Prompt Tools (Qwen3-VL-8B)",
        "Removed 1 file(s)"
      )
    )
    expect(onExtraUninstalled).toHaveBeenCalledWith({
      kind: "prompt-tools",
      provider: "qwenvl",
    })
    await waitFor(() =>
      expect(
        screen.queryByRole("button", {
          name: "Uninstall Prompt Tools (Qwen3-VL-8B)",
        })
      ).toBeNull()
    )
    expect(
      screen.getByRole("button", { name: "Uninstall 4x UltraSharp" })
    ).toBeTruthy()
  })

  it("explains a refused uninstall and keeps the row", async () => {
    host.getStorageReport.mockResolvedValue(report({ extras: EXTRAS }))
    host.uninstallCatalogRow.mockRejectedValueOnce(
      new Error("4x UltraSharp is used by a job in the queue.")
    )
    const onExtraUninstalled = vi.fn()
    render(<SettingsStorageCard onExtraUninstalled={onExtraUninstalled} />)
    await userEvent.click(
      await screen.findByRole("button", { name: "Uninstall 4x UltraSharp" })
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Uninstall" })
    )
    await waitFor(() =>
      expect(notify.notifyHostError).toHaveBeenCalledWith(
        expect.any(Error),
        "Couldn't uninstall 4x UltraSharp"
      )
    )
    expect(onExtraUninstalled).not.toHaveBeenCalled()
    expect(
      await screen.findByRole("button", { name: "Uninstall 4x UltraSharp" })
    ).toBeTruthy()
  })

  it("leaves the section out when nothing is installed", async () => {
    render(<SettingsStorageCard />)
    await screen.findByText("49.00 GB used by your library.")
    expect(screen.queryByText("Upscalers and Prompt Tools")).toBeNull()
  })

  it("shows space by category and what can be freed", async () => {
    render(<SettingsStorageCard />)
    expect(
      await screen.findByText("49.00 GB used by your library.")
    ).toBeTruthy()
    const used = screen.getByRole("list", { name: "Space used" })
    expect(within(used).getByText("Models")).toBeTruthy()
    expect(within(used).getByText("40.00 GB")).toBeTruthy()
    expect(within(used).getByText("ComfyUI runtime")).toBeTruthy()
    // Empty categories are left out.
    expect(within(used).queryByText("Image to Prompt uploads")).toBeNull()

    expect(screen.getByText("Unused model files")).toBeTruthy()
    expect(screen.getByText("Show 2 files")).toBeTruthy()
    expect(screen.getByText("unet/old.safetensors")).toBeTruthy()
  })

  it("asks first, cleans, then measures again", async () => {
    const onUploadsCleaned = vi.fn()
    render(<SettingsStorageCard onUploadsCleaned={onUploadsCleaned} />)
    await userEvent.click(
      await screen.findByRole("button", {
        name: "Delete: Unused model files",
      })
    )
    expect(
      await screen.findByText(
        "This deletes 2 files (12.00 GB). It can't be undone."
      )
    ).toBeTruthy()
    host.getStorageReport.mockResolvedValue(
      report({ cleanups: [report().cleanups[1]] })
    )
    await userEvent.click(screen.getByRole("button", { name: "Delete" }))

    await waitFor(() =>
      expect(host.cleanStorage).toHaveBeenCalledWith("orphanedModels")
    )
    await waitFor(() =>
      expect(notify.notifySuccess).toHaveBeenCalledWith(
        "Freed 12.00 GB",
        "Deleted 2 files."
      )
    )
    await waitFor(() => expect(host.getStorageReport).toHaveBeenCalledTimes(2))
    await waitFor(() =>
      expect(screen.queryByText("Unused model files")).toBeNull()
    )
    expect(onUploadsCleaned).not.toHaveBeenCalled()

    // Cleaning uploads tells the Image to Prompt panel.
    host.cleanStorage.mockResolvedValueOnce({
      removed: 1,
      freedBytes: 2048,
      failed: [],
    })
    await userEvent.click(
      screen.getByRole("button", { name: "Delete: Image to Prompt uploads" })
    )
    await userEvent.click(await screen.findByRole("button", { name: "Delete" }))
    await waitFor(() => expect(onUploadsCleaned).toHaveBeenCalledTimes(1))
  })

  it("warns about files that are still in use", async () => {
    host.cleanStorage.mockResolvedValue({
      removed: 1,
      freedBytes: GB,
      failed: ["vae/old.safetensors"],
    })
    render(<SettingsStorageCard />)
    await userEvent.click(
      await screen.findByRole("button", {
        name: "Delete: Unused model files",
      })
    )
    await userEvent.click(await screen.findByRole("button", { name: "Delete" }))
    await waitFor(() =>
      expect(notify.notifyWarning).toHaveBeenCalledWith(
        "Freed 1.00 GB, but 1 file couldn't be deleted",
        expect.stringContaining("vae/old.safetensors")
      )
    )
  })

  it("lists every data location before removing all app data", async () => {
    render(<SettingsStorageCard />)
    await screen.findByText("49.00 GB used by your library.")
    await userEvent.click(
      screen.getByRole("button", { name: "Remove all app data…" })
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(
      within(dialog).getByText("C:/Users/test/AppData/Roaming/Open Gen Studio")
    ).toBeTruthy()
    expect(host.removeAllAppData).not.toHaveBeenCalled()
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Remove everything and quit" })
    )
    await waitFor(() => expect(host.removeAllAppData).toHaveBeenCalledTimes(1))
  })

  it("explains a refused removal and lets the user try again", async () => {
    host.removeAllAppData.mockRejectedValueOnce(
      new Error("Wait for the data folder move to finish first.")
    )
    render(<SettingsStorageCard />)
    await screen.findByText("49.00 GB used by your library.")
    await userEvent.click(
      screen.getByRole("button", { name: "Remove all app data…" })
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Remove everything and quit" })
    )
    await waitFor(() =>
      expect(notify.notifyHostError).toHaveBeenCalledWith(
        expect.any(Error),
        "Couldn't remove app data"
      )
    )
    expect(
      (
        screen.getByRole("button", {
          name: "Remove all app data…",
        }) as HTMLButtonElement
      ).disabled
    ).toBe(false)
  })

  it("renders nothing outside the desktop app", () => {
    host.isTauri.mockReturnValue(false)
    const { container } = render(<SettingsStorageCard />)
    expect(container.innerHTML).toBe("")
    expect(host.getStorageReport).not.toHaveBeenCalled()
  })
})
