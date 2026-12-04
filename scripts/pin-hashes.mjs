/**
 * Pin the SHA-256 of every file the Official Blueprint and LoRA manifests download.
 *
 * The app checks each download against the `sha256` in its manifest and deletes a file that
 * doesn't match, so these values are what makes a pinned URL mean pinned bytes. Run this
 * after adding or changing a model URL:
 *
 *   bun scripts/pin-hashes.mjs            fill in each missing `sha256`
 *   bun scripts/pin-hashes.mjs --refresh  look every `sha256` up again (after an upstream change)
 *   bun scripts/pin-hashes.mjs --check    compare every pinned `sha256` with upstream; exit 1 on a gap
 *   bun scripts/pin-hashes.mjs <url>...   print the SHA-256 of each URL (for the pins in Rust code)
 *
 * Hashes come from the host's own metadata where it publishes one (Hugging Face LFS, Civitai,
 * GitHub release digests), so multi-gigabyte files are not downloaded; anything else is
 * downloaded once and hashed. `HF_TOKEN` is sent to Hugging Face when set.
 */
import { createHash } from "node:crypto"
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs"
import { join, resolve } from "node:path"

/** Manifest folders whose files this script pins, relative to the repo root. */
export const CONTENT_DIRS = ["content/blueprints", "content/loras"]

/** A lowercase hex SHA-256: what every `sha256` field must hold. */
export const SHA256_RE = /^[0-9a-f]{64}$/

const USER_AGENT = "open-gen-studio-pin-hashes"

/**
 * Where a download URL's hash can be read from: Hugging Face `resolve` links, Civitai
 * download links and GitHub release assets name their file in metadata; anything else
 * (`direct`) has to be downloaded.
 * @param {string} url
 * @returns {{ kind: "hf", repo: string, revision: string, path: string }
 *   | { kind: "civitai", versionId: string }
 *   | { kind: "github", repo: string, tag: string, asset: string }
 *   | { kind: "direct" }}
 */
export function parseSource(url) {
  let parsed
  try {
    parsed = new URL(url)
  } catch {
    return { kind: "direct" }
  }
  const parts = parsed.pathname
    .split("/")
    .filter(Boolean)
    .map(decodeURIComponent)
  const host = parsed.hostname.toLowerCase()
  if (
    host === "huggingface.co" &&
    parts[2] === "resolve" &&
    parts.length >= 5
  ) {
    return {
      kind: "hf",
      repo: `${parts[0]}/${parts[1]}`,
      revision: parts[3],
      path: parts.slice(4).join("/"),
    }
  }
  if (
    (host === "civitai.com" || host === "civitai.red") &&
    parts[0] === "api" &&
    parts[1] === "download" &&
    parts[2] === "models" &&
    /^\d+$/.test(parts[3] ?? "")
  ) {
    return { kind: "civitai", versionId: parts[3] }
  }
  if (
    host === "github.com" &&
    parts[2] === "releases" &&
    parts[3] === "download" &&
    parts.length === 6
  ) {
    return {
      kind: "github",
      repo: `${parts[0]}/${parts[1]}`,
      tag: parts[4],
      asset: parts[5],
    }
  }
  return { kind: "direct" }
}

/**
 * The downloadable entries of one manifest: Blueprint `models` and LoRA `variants`.
 * Entries with no URL are placed by hand and have nothing to pin.
 * @param {Record<string, unknown>} manifest
 * @returns {Array<Record<string, unknown>>}
 */
export function downloadEntries(manifest) {
  const list = [
    ...(Array.isArray(manifest.models) ? manifest.models : []),
    ...(Array.isArray(manifest.variants) ? manifest.variants : []),
  ]
  return list.filter((e) => typeof e?.url === "string" && e.url.trim() !== "")
}

/**
 * `entry` with `sha256` set to `hash`, placed right after `url` so manifests read in order.
 * @param {Record<string, unknown>} entry
 * @param {string} hash
 */
function withSha256(entry, hash) {
  const out = {}
  for (const [key, value] of Object.entries(entry)) {
    if (key === "sha256") continue
    out[key] = value
    if (key === "url") out.sha256 = hash
  }
  return out
}

/**
 * Pin each downloadable entry of `manifest` with `lookup(url)`. Entries that already have a
 * hash keep it unless `refresh` is set.
 * @param {Record<string, unknown>} manifest
 * @param {(url: string) => Promise<string>} lookup
 * @param {{ refresh?: boolean }} [options]
 * @returns {Promise<{ manifest: Record<string, unknown>, changed: string[] }>} the updated
 *   manifest and the URLs whose hash changed
 */
export async function pinManifest(manifest, lookup, { refresh = false } = {}) {
  const changed = []
  const pin = async (entry) => {
    if (typeof entry?.url !== "string" || entry.url.trim() === "") return entry
    if (!refresh && SHA256_RE.test(entry.sha256 ?? "")) return entry
    const hash = await lookup(entry.url.trim())
    if (hash !== entry.sha256) changed.push(entry.url)
    return withSha256(entry, hash)
  }
  const out = { ...manifest }
  for (const key of ["models", "variants"]) {
    if (!Array.isArray(manifest[key])) continue
    out[key] = []
    for (const entry of manifest[key]) out[key].push(await pin(entry))
  }
  return { manifest: out, changed }
}

/**
 * Files that several manifests save to the same place (`path/filename`) but fetch from
 * different URLs or pin to different hashes. Each shared file must have one canonical URL
 * and hash, or whichever Blueprint installs it first decides what the others get.
 * @param {Array<{ source: string, path: string, filename: string, url: string, sha256?: string }>} entries
 * @returns {string[]} one message per conflicting file
 */
export function sharedFileConflicts(entries) {
  const byDest = new Map()
  for (const e of entries) {
    const dest = `${e.path.replace(/[\\/]+$/, "")}/${e.filename}`
    if (!byDest.has(dest)) byDest.set(dest, [])
    byDest.get(dest).push(e)
  }
  const out = []
  for (const [dest, list] of byDest) {
    const urls = new Set(list.map((e) => e.url))
    const hashes = new Set(list.map((e) => e.sha256 ?? ""))
    if (urls.size > 1 || hashes.size > 1) {
      const users = list.map((e) => `${e.source} -> ${e.url}`).join("\n    ")
      out.push(`${dest} comes from more than one source:\n    ${users}`)
    }
  }
  return out
}

/** Every manifest under `dirs` (folders starting with `_` are examples and skipped). */
function manifestPaths(root, dirs) {
  const out = []
  for (const dir of dirs) {
    const abs = join(root, dir)
    if (!existsSync(abs)) continue
    for (const name of readdirSync(abs, { withFileTypes: true })) {
      if (!name.isDirectory() || name.name.startsWith("_")) continue
      const file = join(abs, name.name, "manifest.json")
      if (existsSync(file)) out.push(file)
    }
  }
  return out.sort()
}

async function getJson(url, headers = {}) {
  const res = await fetch(url, {
    headers: { "user-agent": USER_AGENT, ...headers },
  })
  if (!res.ok) throw new Error(`HTTP ${res.status} for ${url}`)
  return res.json()
}

function hfHeaders() {
  const token = process.env.HF_TOKEN?.trim()
  return token ? { authorization: `Bearer ${token}` } : {}
}

/** Download `url` and hash it (only for hosts that publish no hash). */
async function hashByDownload(url) {
  const headers = { "user-agent": USER_AGENT }
  if (new URL(url).hostname === "huggingface.co")
    Object.assign(headers, hfHeaders())
  const res = await fetch(url, { headers })
  if (!res.ok || !res.body) throw new Error(`HTTP ${res.status} for ${url}`)
  const hash = createHash("sha256")
  for await (const chunk of res.body) hash.update(chunk)
  return hash.digest("hex")
}

const hfRepoCache = new Map()

async function hfSha256(source, url) {
  const key = `${source.repo}@${source.revision}`
  if (!hfRepoCache.has(key)) {
    // Model info (with LFS blobs) is public even for gated repos.
    const api = `https://huggingface.co/api/models/${source.repo}/revision/${encodeURIComponent(source.revision)}?blobs=true`
    hfRepoCache.set(key, getJson(api, hfHeaders()))
  }
  const info = await hfRepoCache.get(key)
  const file = (info.siblings ?? []).find((s) => s.rfilename === source.path)
  if (!file)
    throw new Error(
      `${source.path} is not in ${source.repo}@${source.revision}`
    )
  return file.lfs?.sha256 ?? hashByDownload(url)
}

async function civitaiSha256(source) {
  const info = await getJson(
    `https://civitai.com/api/v1/model-versions/${source.versionId}`
  )
  // A bare download link serves the version's primary file.
  const files = info.files ?? []
  const file = files.find((f) => f.primary) ?? files[0]
  const hash = file?.hashes?.SHA256
  if (!hash)
    throw new Error(`Civitai version ${source.versionId} lists no SHA256`)
  return hash.toLowerCase()
}

async function githubSha256(source, url) {
  const release = await getJson(
    `https://api.github.com/repos/${source.repo}/releases/tags/${encodeURIComponent(source.tag)}`
  )
  const asset = (release.assets ?? []).find((a) => a.name === source.asset)
  if (!asset)
    throw new Error(`${source.asset} is not in ${source.repo} ${source.tag}`)
  // GitHub only records digests for assets uploaded since mid-2025.
  if (typeof asset.digest === "string" && asset.digest.startsWith("sha256:")) {
    return asset.digest.slice("sha256:".length).toLowerCase()
  }
  return hashByDownload(url)
}

/**
 * The SHA-256 of the file `url` downloads, from the host's metadata where it has one.
 * @param {string} url
 * @returns {Promise<string>}
 */
export async function lookupSha256(url) {
  const source = parseSource(url)
  const hash =
    source.kind === "hf"
      ? await hfSha256(source, url)
      : source.kind === "civitai"
        ? await civitaiSha256(source)
        : source.kind === "github"
          ? await githubSha256(source, url)
          : await hashByDownload(url)
  if (!SHA256_RE.test(hash)) throw new Error(`bad SHA-256 for ${url}: ${hash}`)
  return hash
}

/** Look each distinct URL up once, however many manifests share it. */
function memo(lookup) {
  const cache = new Map()
  return (url) => {
    if (!cache.has(url)) cache.set(url, lookup(url))
    return cache.get(url)
  }
}

/** `value` as the repo's Prettier would write it, so a pin is the only change in the file. */
async function formatJson(value, file) {
  const raw = `${JSON.stringify(value, null, 2)}\n`
  const prettier = await import("prettier")
  const options = (await prettier.resolveConfig(file)) ?? {}
  return prettier.format(raw, { ...options, filepath: file })
}

async function main(argv) {
  const root = join(import.meta.dirname, "..")
  const urls = argv.filter((a) => !a.startsWith("--"))
  if (urls.length > 0) {
    for (const url of urls) console.log(`${await lookupSha256(url)}  ${url}`)
    return 0
  }
  const check = argv.includes("--check")
  const refresh = argv.includes("--refresh") || check
  const lookup = memo(lookupSha256)
  let failed = 0
  const shared = []
  for (const file of manifestPaths(root, CONTENT_DIRS)) {
    const rel = file.slice(root.length + 1).replaceAll("\\", "/")
    const manifest = JSON.parse(readFileSync(file, "utf8"))
    let result
    try {
      result = await pinManifest(manifest, lookup, { refresh })
    } catch (e) {
      console.error(`${rel}: ${e.message}`)
      failed++
      continue
    }
    for (const e of downloadEntries(result.manifest)) {
      shared.push({
        source: rel,
        path: e.path ?? "loras",
        filename: e.filename,
        url: e.url,
        sha256: e.sha256,
      })
    }
    if (result.changed.length === 0) continue
    if (check) {
      for (const url of result.changed)
        console.error(`${rel}: sha256 missing or stale for ${url}`)
      failed++
    } else {
      writeFileSync(file, await formatJson(result.manifest, file))
      console.log(`${rel}: pinned ${result.changed.length} file(s)`)
    }
  }
  for (const msg of sharedFileConflicts(shared)) {
    console.error(msg)
    failed++
  }
  if (failed > 0) {
    console.error(`${failed} problem(s) found`)
    return 1
  }
  console.log(check ? "Every pinned hash matches upstream." : "Done.")
  return 0
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  process.exitCode = await main(process.argv.slice(2))
}
