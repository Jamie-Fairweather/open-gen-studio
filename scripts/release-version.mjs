/**
 * Set the app version in every file that carries it, check they all agree, and derive the
 * MSIX package version from it. This is the only supported way to bump the version (the
 * release workflows run it; people rarely need to):
 *
 *   bun run release:version <semver>   write <semver> (no "v") into every file in VERSION_SITES
 *   bun run release:check              exit 1 unless every site holds the same version
 *   bun scripts/release-version.mjs --msix [--store]
 *                                      print the MSIX Identity Version (used by packaging/msix/pack.ps1)
 *
 * See docs/contributing/release-version.md for the release checklist.
 */
import { existsSync, readFileSync, writeFileSync } from "node:fs"
import { join, resolve } from "node:path"

/** Repo root, so the CLI works from any folder. */
const REPO_ROOT = resolve(import.meta.dirname, "..")

/** Strict SemVer 2.0.0 (https://semver.org), without a leading "v". */
const SEMVER_RE =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/

/** Largest value one part of an MSIX version (Major.Minor.Build.Revision) may hold. */
export const MSIX_PART_MAX = 65535

/**
 * Every place the app version is written. Each `pattern` has three groups: the text before
 * the version, the version, and the text after it; exactly one match per site is replaced.
 * @type {readonly { file: string, label: string, pattern: RegExp, encode?: (v: string) => string, decode?: (v: string) => string }[]}
 */
export const VERSION_SITES = [
  {
    file: "package.json",
    label: "version",
    pattern: /^( {2}"version": ")([^"]*)(")/m,
  },
  {
    file: "backend/tauri.conf.json",
    label: "version",
    pattern: /^( {2}"version": ")([^"]*)(")/m,
  },
  {
    file: "backend/Cargo.toml",
    label: "[package] version",
    // The `version` line inside `[package]`, before the next `[section]`.
    pattern: /^(\[package\]\r?\n(?:(?!\[)[^\n]*\n)*?version = ")([^"]*)(")/m,
  },
  {
    file: "backend/Cargo.lock",
    label: "open-gen-studio package",
    pattern:
      /^(\[\[package\]\]\r?\nname = "open-gen-studio"\r?\nversion = ")([^"]*)(")/m,
  },
  {
    file: "frontend/lib/legal.ts",
    label: "APP_VERSION_FALLBACK",
    pattern: /^(export const APP_VERSION_FALLBACK = ")([^"]*)(")/m,
  },
  {
    file: "README.md",
    label: "status badge",
    pattern: /(img\.shields\.io\/badge\/status-)(.+?)(-[a-z]+\?)/,
    // Shields.io reads "-" as its separator, so a literal dash is written "--".
    encode: (v) => v.replaceAll("-", "--"),
    decode: (v) => v.replaceAll("--", "-"),
  },
  {
    file: "README.md",
    label: "early development note",
    pattern: /(Early development \(`)([^`]*)(`\))/,
  },
  {
    file: "PRODUCT.md",
    label: "early product note",
    pattern: /(Early product \(`)([^`]*)(`\))/,
  },
]

/**
 * Parse a SemVer string.
 * @param {string} version e.g. `0.3.0` or `0.3.0-beta.2`
 * @returns {{ major: number, minor: number, patch: number, prerelease: string[] }}
 * @throws {Error} when `version` is not strict SemVer (a leading "v" is refused too)
 */
export function parseSemver(version) {
  const m = SEMVER_RE.exec(version)
  if (!m) {
    throw new Error(
      `"${version}" is not a SemVer version like 0.3.0 or 0.3.0-beta.1 (no "v" prefix)`
    )
  }
  return {
    major: Number(m[1]),
    minor: Number(m[2]),
    patch: Number(m[3]),
    prerelease: m[4] ? m[4].split(".") : [],
  }
}

/**
 * The MSIX Identity Version for an app version.
 *
 * A release `X.Y.Z` is `X.Y.Z.0`. Partner Center reserves the fourth part (revision) and
 * needs it to be 0, so a Store package can only be a release. A pre-release such as
 * `0.3.0-beta.2` packs for local sideload only, as `0.3.0.2`: its trailing number becomes
 * the revision, so later pre-releases of the same version install over earlier ones.
 * @param {string} version the app version (SemVer)
 * @param {{ store?: boolean }} [options] `store: true` for a Partner Center upload
 * @returns {string} `Major.Minor.Build.Revision`
 * @throws {Error} when the version can't be expressed as an MSIX version
 */
export function msixVersion(version, { store = false } = {}) {
  const { major, minor, patch, prerelease } = parseSemver(version)
  for (const [name, part] of [
    ["major", major],
    ["minor", minor],
    ["patch", patch],
  ]) {
    if (part > MSIX_PART_MAX) {
      throw new Error(
        `${version}: the ${name} number ${part} is above ${MSIX_PART_MAX}, the most an MSIX version part can hold`
      )
    }
  }
  if (prerelease.length === 0) return `${major}.${minor}.${patch}.0`
  if (store) {
    throw new Error(
      `${version} is a pre-release. Microsoft Store packages must be a release version: ` +
        `Partner Center needs the last part of the MSIX version to be 0, so ` +
        `${major}.${minor}.${patch}-… and ${major}.${minor}.${patch} would both be ` +
        `${major}.${minor}.${patch}.0. Pack it with -SignLocal for sideload testing instead.`
    )
  }
  const last = prerelease[prerelease.length - 1]
  const revision = /^\d+$/.test(last) ? Number(last) : NaN
  if (!(revision >= 1 && revision <= MSIX_PART_MAX)) {
    throw new Error(
      `${version}: a pre-release must end in a number from 1 to ${MSIX_PART_MAX} ` +
        `(e.g. ${major}.${minor}.${patch}-beta.1); it becomes the MSIX revision`
    )
  }
  return `${major}.${minor}.${patch}.${revision}`
}

/**
 * Read the version one site holds.
 * @param {string} text the file's contents
 * @param {(typeof VERSION_SITES)[number]} site
 * @returns {string | null} the version, or null when the site isn't in the file
 */
export function readSite(text, site) {
  const m = site.pattern.exec(text)
  if (!m) return null
  return site.decode ? site.decode(m[2]) : m[2]
}

/**
 * Write a version into one site.
 * @param {string} text the file's contents
 * @param {(typeof VERSION_SITES)[number]} site
 * @param {string} version the new app version
 * @returns {string} the file's new contents
 * @throws {Error} when the site isn't in the file
 */
export function writeSite(text, site, version) {
  if (!site.pattern.test(text)) {
    throw new Error(`${site.file}: could not find the ${site.label}`)
  }
  const value = site.encode ? site.encode(version) : version
  return text.replace(site.pattern, (_, before, _old, after) => {
    return `${before}${value}${after}`
  })
}

/**
 * Every site's current version.
 * @param {(file: string) => string} readFile reads a repo-relative file
 * @returns {{ file: string, label: string, version: string | null }[]}
 */
export function readVersions(readFile) {
  return VERSION_SITES.map((site) => ({
    file: site.file,
    label: site.label,
    version: readSite(readFile(site.file), site),
  }))
}

/**
 * The version every site agrees on.
 * @param {(file: string) => string} readFile reads a repo-relative file
 * @returns {string} the app version
 * @throws {Error} listing each site that is missing or holds a different version than package.json
 */
export function currentVersion(readFile) {
  const found = readVersions(readFile)
  const expected = found[0].version
  const bad = found.filter((s) => s.version === null || s.version !== expected)
  if (expected === null || bad.length > 0) {
    const lines = found.map(
      (s) => `  ${s.file} (${s.label}): ${s.version ?? "not found"}`
    )
    throw new Error(
      `The app version is not the same everywhere:\n${lines.join("\n")}\n` +
        `Run: bun run release:version <semver>`
    )
  }
  return expected
}

/**
 * Write `version` into every site, file by file.
 * @param {string} version the new app version
 * @param {(file: string) => string} readFile reads a repo-relative file
 * @param {(file: string, text: string) => void} writeFile writes a repo-relative file
 * @returns {string[]} the files that changed
 * @throws {Error} when `version` can't be packed as an MSIX, or a site is missing (nothing is written then)
 */
export function bumpVersion(version, readFile, writeFile) {
  msixVersion(version)
  const updated = new Map()
  for (const site of VERSION_SITES) {
    const text = updated.get(site.file) ?? readFile(site.file)
    updated.set(site.file, writeSite(text, site, version))
  }
  const changed = []
  for (const [file, text] of updated) {
    if (text === readFile(file)) continue
    writeFile(file, text)
    changed.push(file)
  }
  return changed
}

/**
 * Run the CLI.
 * @param {string[]} args command-line arguments
 * @returns {number} exit code
 */
function main(args) {
  const readFile = (file) => readFileSync(join(REPO_ROOT, file), "utf8")
  const writeFile = (file, text) =>
    writeFileSync(join(REPO_ROOT, file), text, "utf8")
  try {
    if (args[0] === "--check") {
      console.log(
        `App version ${currentVersion(readFile)} is the same everywhere.`
      )
      return 0
    }
    if (args[0] === "--msix") {
      const store = args.includes("--store")
      console.log(msixVersion(currentVersion(readFile), { store }))
      return 0
    }
    const version = args[0]
    if (!version || version.startsWith("-")) {
      console.error(
        "Usage: bun run release:version <semver>   (or --check, or --msix [--store])"
      )
      return 2
    }
    const changed = bumpVersion(version, readFile, writeFile)
    for (const file of changed) console.log(`updated ${file}`)
    console.log(`App version is now ${version} (MSIX ${msixVersion(version)}).`)
    const notes = `docs/release-notes/${version}.md`
    const prerelease = parseSemver(version).prerelease.length > 0
    if (!prerelease && !existsSync(join(REPO_ROOT, notes))) {
      console.log(
        `No ${notes} yet, so the release notes will be made from the commits.`
      )
    }
    return 0
  } catch (e) {
    console.error(e instanceof Error ? e.message : String(e))
    return 1
  }
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  process.exitCode = main(process.argv.slice(2))
}
