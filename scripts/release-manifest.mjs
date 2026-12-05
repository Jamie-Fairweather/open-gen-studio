/**
 * Get an NSIS build ready for a GitHub release: the installer and, for a release, its
 * signature and the update feed (`latest.json`) the app's updater reads (`plugins.updater` in
 * backend/tauri.conf.json). `.github/workflows/release.yml` and `release-rc.yml` run it; it
 * also works locally.
 *
 *   bun scripts/release-manifest.mjs --check [<tag>]
 *       print the app version. Exit 1 unless every version site agrees (release:check) and
 *       <tag> (when given) is v<version>.
 *   bun scripts/release-manifest.mjs --assemble --repo <owner/name> [--notes <file>] [--no-updater]
 *                                    [--bundle-dir <dir>] [--out <dir>]
 *       copy the NSIS installer (renamed without spaces) into <out> (default release-assets/)
 *       and write notes.md beside it, from <file> (default docs/release-notes/<version>.md).
 *       Without --no-updater it also copies the installer's .sig and writes latest.json;
 *       --no-updater is for an install-only release candidate built without them.
 *
 * See docs/contributing/release-version.md for the release checklist.
 */
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs"
import { join, resolve } from "node:path"
import { currentVersion } from "./release-version.mjs"

/** Repo root, so the CLI works from any folder. */
const REPO_ROOT = resolve(import.meta.dirname, "..")

/** The updater's key for 64-bit Windows in `latest.json` (`{os}-{arch}`). */
export const UPDATER_PLATFORM = "windows-x86_64"

/**
 * The git tag for an app version.
 * @param {string} version e.g. `0.3.0`
 * @returns {string} e.g. `v0.3.0`
 */
export function releaseTag(version) {
  return `v${version}`
}

/**
 * Refuse a tag that isn't the app version's.
 * @param {string} tag the pushed tag, e.g. `v0.3.0`
 * @param {string} version the app version every site agrees on
 * @throws {Error} when they differ
 */
export function checkTag(tag, version) {
  if (tag !== releaseTag(version)) {
    throw new Error(
      `The tag ${tag} doesn't match the app version ${version} (expected ${releaseTag(version)}). ` +
        `Run bun run release:version <semver>, commit, and tag that commit v<semver>.`
    )
  }
}

/**
 * Where a version's release notes live.
 * @param {string} version the app version
 * @returns {string} repo-relative path
 */
export function releaseNotesPath(version) {
  return `docs/release-notes/${version}.md`
}

/**
 * The release notes as the update dialog shows them: the file without its `# <version>`
 * heading and `**Released:**` line (the dialog already names the version).
 * @param {string} markdown the release notes file
 * @returns {string} the notes, trimmed
 */
export function updateNotes(markdown) {
  const lines = markdown.replaceAll("\r\n", "\n").split("\n")
  // Only the block at the top: the first other line ends it, so `## Fixed` and the rest stay.
  const top = (line) =>
    line.trim() === "" ||
    /^#\s+\S/.test(line) ||
    /^\*\*Released:\*\*/.test(line.trim())
  let start = 0
  while (start < lines.length && top(lines[start])) start += 1
  return lines.slice(start).join("\n").trim()
}

/**
 * The installer `tauri build` writes for a version.
 * @param {string} productName `productName` from tauri.conf.json
 * @param {string} version the app version
 * @returns {string} e.g. `Open Gen Studio_0.3.0_x64-setup.exe`
 */
export function installerFileName(productName, version) {
  return `${productName}_${version}_x64-setup.exe`
}

/**
 * The installer's name on the release. GitHub turns spaces in asset names into dots, so it is
 * renamed to something that survives the upload unchanged (the signature covers the bytes,
 * not the name).
 * @param {string} productName `productName` from tauri.conf.json
 * @param {string} version the app version
 * @returns {string} e.g. `Open-Gen-Studio_0.3.0_x64-setup.exe`
 */
export function installerAssetName(productName, version) {
  return installerFileName(productName.replaceAll(" ", "-"), version)
}

/**
 * Where a release asset downloads from once the release is published.
 * @param {string} repo `owner/name`
 * @param {string} version the app version
 * @param {string} assetName the asset's file name
 * @returns {string} the download URL
 */
export function assetUrl(repo, version, assetName) {
  return `https://github.com/${repo}/releases/download/${releaseTag(version)}/${encodeURIComponent(assetName)}`
}

/**
 * The update feed for one release, in the shape tauri-plugin-updater reads.
 * @param {{ version: string, notes: string, pubDate: Date, url: string, signature: string }} release
 *   `signature` is the text of the installer's `.sig` file
 * @returns {{ version: string, notes: string, pub_date: string, platforms: Record<string, { signature: string, url: string }> }}
 * @throws {Error} when the signature is empty
 */
export function buildLatestJson({ version, notes, pubDate, url, signature }) {
  const sig = signature.trim()
  if (!sig) throw new Error("The installer's .sig file is empty.")
  return {
    version,
    notes,
    // RFC 3339 without milliseconds.
    pub_date: pubDate.toISOString().replace(/\.\d{3}Z$/, "Z"),
    platforms: { [UPDATER_PLATFORM]: { signature: sig, url } },
  }
}

/**
 * The app version, checked for a release: every site agrees and the tag matches.
 * @param {(file: string) => string} readFile reads a repo-relative file
 * @param {string} [tag] the release tag, when there is one
 * @returns {string} the app version
 * @throws {Error} saying what to fix
 */
export function checkRelease(readFile, tag) {
  const version = currentVersion(readFile)
  if (tag) checkTag(tag, version)
  return version
}

/**
 * The release notes Markdown, refused when it says nothing.
 * @param {string} file where it was read from, for the message
 * @param {string | null} markdown its text, or null when it doesn't exist
 * @returns {string} the notes file's text
 * @throws {Error} when it is missing or empty
 */
export function requireNotes(file, markdown) {
  if (markdown === null || !updateNotes(markdown)) {
    throw new Error(
      `Write ${file} first (see docs/release-notes/): the release and the update dialog show it.`
    )
  }
  return markdown
}

/**
 * Read `--name value` from the arguments.
 * @param {string[]} args command-line arguments
 * @param {string} name e.g. `--repo`
 * @returns {string | undefined}
 */
function option(args, name) {
  const i = args.indexOf(name)
  return i >= 0 ? args[i + 1] : undefined
}

/**
 * Copy the installer from `bundleDir` into `out` and write the release body (`notes.md`)
 * beside it. With `updater` (the default) also copy its signature and write the feed
 * (`latest.json`); without it (an install-only release candidate) neither is made.
 * @param {{ version: string, productName: string, notesMarkdown: string, repo: string, bundleDir: string, out: string, now?: Date, updater?: boolean }} release
 *   `notesMarkdown` is the release notes file; `repo` is `owner/name`
 * @returns {string[]} the files written: installer, signature, latest.json, notes.md
 *   (installer and notes.md only without `updater`)
 * @throws {Error} when the installer, or its signature with `updater`, isn't in `bundleDir`
 */
export function assembleRelease({
  version,
  productName,
  notesMarkdown,
  repo,
  bundleDir,
  out,
  now = new Date(),
  updater = true,
}) {
  const installer = join(bundleDir, installerFileName(productName, version))
  if (!existsSync(installer)) {
    const build = updater ? "desktop:build" : "desktop:build:unsigned"
    throw new Error(`No installer at ${installer}. Run bun run ${build} first.`)
  }
  const assetName = installerAssetName(productName, version)
  const notes = updateNotes(notesMarkdown)
  if (!updater) {
    mkdirSync(out, { recursive: true })
    const files = {
      installer: join(out, assetName),
      notes: join(out, "notes.md"),
    }
    copyFileSync(installer, files.installer)
    writeFileSync(files.notes, `${notes}\n`)
    return Object.values(files)
  }
  if (!existsSync(`${installer}.sig`)) {
    throw new Error(
      `No signature at ${installer}.sig. Build with TAURI_SIGNING_PRIVATE_KEY and ` +
        `TAURI_SIGNING_PRIVATE_KEY_PASSWORD set (see docs/contributing/release-version.md).`
    )
  }
  mkdirSync(out, { recursive: true })
  const signature = readFileSync(`${installer}.sig`, "utf8")
  const latest = buildLatestJson({
    version,
    notes,
    pubDate: now,
    url: assetUrl(repo, version, assetName),
    signature,
  })
  const files = {
    installer: join(out, assetName),
    sig: join(out, `${assetName}.sig`),
    latest: join(out, "latest.json"),
    notes: join(out, "notes.md"),
  }
  copyFileSync(installer, files.installer)
  writeFileSync(files.sig, signature)
  writeFileSync(files.latest, `${JSON.stringify(latest, null, 2)}\n`)
  writeFileSync(files.notes, `${notes}\n`)
  return Object.values(files)
}

/**
 * `--assemble`: check the release, then {@link assembleRelease} from the build output.
 * @param {string[]} args command-line arguments
 * @param {(file: string) => string} readFile reads a repo-relative file
 * @returns {string[]} the files written
 * @throws {Error} when the arguments, version, notes or build output aren't right
 */
function assemble(args, readFile) {
  const repo = option(args, "--repo")
  if (!repo || !/^[\w.-]+\/[\w.-]+$/.test(repo)) {
    throw new Error(
      "Pass --repo <owner/name>, e.g. --repo Jamie-Fairweather/open-gen-studio"
    )
  }
  const version = checkRelease(readFile)
  const target =
    process.env.CARGO_TARGET_DIR || join(REPO_ROOT, "backend", "target")
  const notesOption = option(args, "--notes")
  const notesFile = notesOption
    ? resolve(notesOption)
    : join(REPO_ROOT, releaseNotesPath(version))
  const notesMarkdown = requireNotes(
    notesOption ?? releaseNotesPath(version),
    existsSync(notesFile) ? readFileSync(notesFile, "utf8") : null
  )
  return assembleRelease({
    version,
    productName: JSON.parse(readFile("backend/tauri.conf.json")).productName,
    notesMarkdown,
    updater: !args.includes("--no-updater"),
    repo,
    bundleDir: resolve(
      option(args, "--bundle-dir") ?? join(target, "release", "bundle", "nsis")
    ),
    out: resolve(option(args, "--out") ?? join(REPO_ROOT, "release-assets")),
  })
}

/**
 * Run the CLI.
 * @param {string[]} args command-line arguments
 * @returns {number} exit code
 */
function main(args) {
  const readFile = (file) => readFileSync(join(REPO_ROOT, file), "utf8")
  try {
    if (args[0] === "--check") {
      const tag = args[1] || undefined
      console.log(checkRelease(readFile, tag))
      return 0
    }
    if (args[0] === "--assemble") {
      for (const file of assemble(args, readFile)) console.log(`wrote ${file}`)
      return 0
    }
    console.error(
      "Usage: bun scripts/release-manifest.mjs --check [<tag>]\n" +
        "       bun scripts/release-manifest.mjs --assemble --repo <owner/name> [--notes <file>] [--no-updater] [--bundle-dir <dir>] [--out <dir>]"
    )
    return 2
  } catch (e) {
    console.error(e instanceof Error ? e.message : String(e))
    return 1
  }
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  process.exitCode = main(process.argv.slice(2))
}
