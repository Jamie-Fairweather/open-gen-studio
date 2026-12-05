import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { afterEach, describe, expect, it } from "vitest"
import {
  UPDATER_PLATFORM,
  assembleRelease,
  assetUrl,
  buildLatestJson,
  checkRelease,
  checkTag,
  installerAssetName,
  installerFileName,
  releaseNotesPath,
  releaseTag,
  requireNotes,
  updateNotes,
} from "./release-manifest.mjs"
import { currentVersion } from "./release-version.mjs"

const REPO_ROOT = resolve(import.meta.dirname, "..")
const readRepo = (file) => readFileSync(join(REPO_ROOT, file), "utf8")

const NOTES = [
  "# 0.3.0",
  "",
  "**Released:** 2026-12-20",
  "",
  "In-app updates for the direct download.",
  "",
  "## Added",
  "",
  "- **Updates.** The app offers new versions and installs them.",
  "",
].join("\r\n")

const SIGNATURE =
  "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkK\n"

const temps = []
function tempDir() {
  const dir = mkdtempSync(join(tmpdir(), "ogs-release-"))
  temps.push(dir)
  return dir
}

afterEach(() => {
  for (const dir of temps.splice(0))
    rmSync(dir, { recursive: true, force: true })
})

describe("release tag", () => {
  it("is the version with a v", () => {
    expect(releaseTag("0.3.0")).toBe("v0.3.0")
    expect(releaseTag("0.3.0-beta.1")).toBe("v0.3.0-beta.1")
  })

  it("refuses a tag that isn't the app version's", () => {
    expect(() => checkTag("v0.3.0", "0.3.0")).not.toThrow()
    expect(() => checkTag("v0.3.1", "0.3.0")).toThrow(
      /v0\.3\.1 doesn't match the app version 0\.3\.0/
    )
    expect(() => checkTag("0.3.0", "0.3.0")).toThrow(/expected v0\.3\.0/)
  })
})

describe("checkRelease", () => {
  const version = currentVersion(readRepo)

  it("answers the app version when the tag matches", () => {
    expect(checkRelease(readRepo, releaseTag(version))).toBe(version)
    // Without a tag it only checks that every site agrees.
    expect(checkRelease(readRepo)).toBe(version)
  })

  it("refuses a mismatched tag", () => {
    expect(() => checkRelease(readRepo, "v99.0.0")).toThrow(
      /doesn't match the app version/
    )
  })

  it("doesn't need written notes (the workflows can make them from commits)", () => {
    const noNotes = (f) => {
      if (f.startsWith("docs/release-notes/")) throw new Error(`no ${f}`)
      return readRepo(f)
    }
    expect(checkRelease(noNotes, releaseTag(version))).toBe(version)
  })
})

describe("requireNotes", () => {
  it("passes notes with something to say", () => {
    expect(requireNotes("notes.md", NOTES)).toBe(NOTES)
  })

  it("refuses missing or empty notes, naming the file", () => {
    expect(() => requireNotes(releaseNotesPath("0.3.0"), null)).toThrow(
      "Write docs/release-notes/0.3.0.md first"
    )
    expect(() => requireNotes("notes.md", "# 0.3.0\n\n")).toThrow(
      "Write notes.md first"
    )
  })
})

describe("update notes", () => {
  it("drops the version heading and release date, keeping the rest", () => {
    expect(updateNotes(NOTES)).toBe(
      [
        "In-app updates for the direct download.",
        "",
        "## Added",
        "",
        "- **Updates.** The app offers new versions and installs them.",
      ].join("\n")
    )
  })

  it("keeps notes that start straight with a section", () => {
    expect(updateNotes("# 0.3.0\n\n## Fixed\n\n- A bug.\n")).toBe(
      "## Fixed\n\n- A bug."
    )
  })

  it("reads the real notes in docs/release-notes", () => {
    const notes = updateNotes(readRepo(releaseNotesPath("0.2.2")))
    expect(notes.startsWith("Store first-run now finishes")).toBe(true)
    expect(notes).toContain("## Fixed")
  })
})

describe("latest.json", () => {
  it("is built in the shape the updater reads", () => {
    const url = assetUrl(
      "Jamie-Fairweather/open-gen-studio",
      "0.3.0",
      installerAssetName("Open Gen Studio", "0.3.0")
    )
    expect(url).toBe(
      "https://github.com/Jamie-Fairweather/open-gen-studio/releases/download/v0.3.0/Open-Gen-Studio_0.3.0_x64-setup.exe"
    )
    expect(
      buildLatestJson({
        version: "0.3.0",
        notes: updateNotes(NOTES),
        pubDate: new Date("2026-12-20T10:11:12.345Z"),
        url,
        signature: SIGNATURE,
      })
    ).toEqual({
      version: "0.3.0",
      notes: updateNotes(NOTES),
      pub_date: "2026-12-20T10:11:12Z",
      platforms: {
        "windows-x86_64": { signature: SIGNATURE.trim(), url },
      },
    })
    expect(UPDATER_PLATFORM).toBe("windows-x86_64")
  })

  it("refuses an empty signature", () => {
    expect(() =>
      buildLatestJson({
        version: "0.3.0",
        notes: "",
        pubDate: new Date(),
        url: "https://example.invalid/a.exe",
        signature: " \n",
      })
    ).toThrow(/\.sig file is empty/)
  })
})

describe("assembleRelease", () => {
  const release = (bundleDir, out) => ({
    version: "0.3.0-beta.1",
    productName: "Open Gen Studio",
    notesMarkdown: NOTES,
    repo: "Jamie-Fairweather/open-gen-studio",
    bundleDir,
    out,
    now: new Date("2026-12-20T10:00:00Z"),
  })

  it("copies the signed installer under a name GitHub keeps, with the feed and notes", () => {
    const bundle = tempDir()
    const out = join(tempDir(), "assets")
    const built = join(
      bundle,
      installerFileName("Open Gen Studio", "0.3.0-beta.1")
    )
    expect(built.endsWith("Open Gen Studio_0.3.0-beta.1_x64-setup.exe")).toBe(
      true
    )
    writeFileSync(built, "installer bytes")
    writeFileSync(`${built}.sig`, SIGNATURE)

    const files = assembleRelease(release(bundle, out))
    const asset = "Open-Gen-Studio_0.3.0-beta.1_x64-setup.exe"
    expect(files).toEqual([
      join(out, asset),
      join(out, `${asset}.sig`),
      join(out, "latest.json"),
      join(out, "notes.md"),
    ])
    expect(readFileSync(join(out, asset), "utf8")).toBe("installer bytes")
    expect(readFileSync(join(out, `${asset}.sig`), "utf8")).toBe(SIGNATURE)
    expect(JSON.parse(readFileSync(join(out, "latest.json"), "utf8"))).toEqual({
      version: "0.3.0-beta.1",
      notes: updateNotes(NOTES),
      pub_date: "2026-12-20T10:00:00Z",
      platforms: {
        "windows-x86_64": {
          signature: SIGNATURE.trim(),
          url: `https://github.com/Jamie-Fairweather/open-gen-studio/releases/download/v0.3.0-beta.1/${asset}`,
        },
      },
    })
    expect(readFileSync(join(out, "notes.md"), "utf8")).toBe(
      `${updateNotes(NOTES)}\n`
    )
  })

  it("without updater files copies only the installer and notes (a release candidate)", () => {
    const bundle = tempDir()
    const out = join(tempDir(), "assets")
    const version = "0.3.0-rc.1"
    writeFileSync(
      join(bundle, installerFileName("Open Gen Studio", version)),
      "installer bytes"
    )
    const files = assembleRelease({
      ...release(bundle, out),
      version,
      notesMarkdown: "## Features\n\n- Image export",
      updater: false,
    })
    const asset = "Open-Gen-Studio_0.3.0-rc.1_x64-setup.exe"
    expect(files).toEqual([join(out, asset), join(out, "notes.md")])
    expect(readFileSync(join(out, asset), "utf8")).toBe("installer bytes")
    expect(readFileSync(join(out, "notes.md"), "utf8")).toBe(
      "## Features\n\n- Image export\n"
    )
    expect(existsSync(join(out, "latest.json"))).toBe(false)
  })

  it("names the unsigned build when an install-only installer is missing", () => {
    expect(() =>
      assembleRelease({ ...release(tempDir(), tempDir()), updater: false })
    ).toThrow(/desktop:build:unsigned/)
  })

  it("says what's missing when the build wasn't signed", () => {
    const bundle = tempDir()
    expect(() => assembleRelease(release(bundle, tempDir()))).toThrow(
      /No installer at .*desktop:build/
    )
    writeFileSync(
      join(bundle, installerFileName("Open Gen Studio", "0.3.0-beta.1")),
      "installer bytes"
    )
    expect(() => assembleRelease(release(bundle, tempDir()))).toThrow(
      /No signature at .*TAURI_SIGNING_PRIVATE_KEY/
    )
  })
})
