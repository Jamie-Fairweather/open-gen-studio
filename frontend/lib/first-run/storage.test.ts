import { describe, expect, it } from "vitest"
import type { DataDirInfo } from "@/lib/host"
import {
  planStorageConfirm,
  sameDataDirPath,
  storageChoiceFromInfo,
  storageSpaceSummary,
} from "./storage"

describe("storageSpaceSummary", () => {
  const gb = 1024 ** 3
  it("says free and total space, and flags under 50 GB", () => {
    expect(
      storageSpaceSummary({ freeBytes: 120 * gb, totalBytes: 500 * gb })
    ).toEqual({ text: "120.00 GB free of 500.00 GB", low: false })
    expect(
      storageSpaceSummary({ freeBytes: 49 * gb, totalBytes: 256 * gb })
    ).toEqual({ text: "49.00 GB free of 256.00 GB", low: true })
    expect(
      storageSpaceSummary({ freeBytes: 50 * gb, totalBytes: null })
    ).toEqual({ text: "50.00 GB free", low: false })
  })

  it("shows nothing when the OS can't say", () => {
    expect(storageSpaceSummary(null)).toBeNull()
    expect(
      storageSpaceSummary({ freeBytes: null, totalBytes: 500 * gb })
    ).toBeNull()
  })
})

function info(partial: Partial<DataDirInfo> = {}): DataDirInfo {
  return {
    path: "C:/Users/test/Open Gen Studio",
    isCustom: false,
    locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
    defaultPath: "C:/Users/test/Open Gen Studio",
    storageChosen: true,
    ...partial,
  }
}

const custom = info({ path: "D:/Open Gen Studio", isCustom: true })

describe("storageChoiceFromInfo", () => {
  it("starts on the current custom folder", () => {
    expect(storageChoiceFromInfo(custom)).toEqual({
      mode: "custom",
      customPath: "D:/Open Gen Studio",
    })
  })

  it("starts on Default for the default folder or unknown info", () => {
    expect(storageChoiceFromInfo(info())).toEqual({
      mode: "default",
      customPath: null,
    })
    expect(storageChoiceFromInfo(null)).toEqual({
      mode: "default",
      customPath: null,
    })
  })
})

describe("planStorageConfirm", () => {
  it("changes nothing when the choice is where the library already is", () => {
    expect(planStorageConfirm(custom, "D:/Open Gen Studio")).toEqual({
      action: "skip",
    })
    expect(planStorageConfirm(info(), null)).toEqual({ action: "skip" })
  })

  it("moves (with the move overlay) when an existing library changes folder", () => {
    // Back to Default from a custom folder: a real move, not a silent one.
    expect(planStorageConfirm(custom, null)).toEqual({ action: "move" })
    expect(planStorageConfirm(info(), "E:/Elsewhere")).toEqual({
      action: "move",
    })
  })

  it("always saves a first pick", () => {
    const fresh = info({ storageChosen: false })
    expect(planStorageConfirm(fresh, null)).toEqual({ action: "set" })
    expect(planStorageConfirm(fresh, "D:/Lib")).toEqual({ action: "set" })
    expect(planStorageConfirm(null, null)).toEqual({ action: "set" })
  })
})

describe("sameDataDirPath", () => {
  it("ignores slash style, trailing slashes, and drive-path case", () => {
    expect(sameDataDirPath("D:\\Open Gen Studio\\", "d:/open gen studio")).toBe(
      true
    )
    expect(sameDataDirPath("D:/A", "D:/B")).toBe(false)
  })

  it("keeps case for non-drive paths", () => {
    expect(sameDataDirPath("/home/a/Lib", "/home/a/lib")).toBe(false)
    expect(sameDataDirPath("/home/a/Lib/", "/home/a/Lib")).toBe(true)
  })
})
