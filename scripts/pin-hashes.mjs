/**
 * Pin every file the Official Blueprint and LoRA manifests download: its SHA-256, and for
 * Hugging Face links the commit the file is read from.
 *
 * The app checks each download against the `sha256` in its manifest and deletes a file that
 * doesn't match, so these values are what makes a pinned URL mean pinned bytes. A Hugging
 * Face link names a commit (`resolve/<40 hex>`) rather than a branch, so an upstream
 * re-upload can't change what the link serves and fail every install. Run this after adding
 * or changing a model URL:
 *
 *   bun scripts/pin-hashes.mjs            fill in each missing `sha256` and pin each Hugging
 *                                         Face branch link (`resolve/main`) to its commit
 *   bun scripts/pin-hashes.mjs --refresh  move every Hugging Face link to its repo's latest
 *                                         commit and look every `sha256` up again
 *   bun scripts/pin-hashes.mjs --check    check every URL and `sha256` against the host;
 *                                         exit 1 on a gap (no hash, no commit, or a mismatch)
 *   bun scripts/pin-hashes.mjs <url>...   print the pinned URL and SHA-256 of each URL (for
 *                                         the pins in Rust and TypeScript code)
 *
 * Hashes come from the host's own metadata where it publishes one (Hugging Face LFS, Civitai,
 * GitHub release digests), so multi-gigabyte files are not downloaded; anything else is
 * downloaded once and hashed. `HF_TOKEN` is sent to Hugging Face and `CIVITAI_API_KEY` to
 * Civitai when set.
 */
import { createHash } from "node:crypto"
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs"
import { join, resolve } from "node:path"

/** Manifest folders whose files this script pins, relative to the repo root. */
export const CONTENT_DIRS = ["content/blueprints", "content/loras"]

/** A lowercase hex SHA-256: what every `sha256` field must hold. */
export const SHA256_RE = /^[0-9a-f]{64}$/

/** A full Hugging Face (git) commit id: what a pinned `resolve/<revision>` link names. */
export const COMMIT_RE = /^[0-9a-f]{40}$/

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
 * The Hugging Face download link for `path` in `repo` at `revision`, keeping `search` (a
 * query such as `?download=true`) from the link it replaces.
 * @param {{ repo: string, revision: string, path: string }} file
 * @param {string} [search]
 */
export function hfResolveUrl({ repo, revision, path }, search = "") {
  const encode = (s) => s.split("/").map(encodeURIComponent).join("/")
  return `https://huggingface.co/${encode(repo)}/resolve/${encodeURIComponent(revision)}/${encode(path)}${search}`
}

/**
 * True when `url` is pinned to fixed bytes by its form alone: a Hugging Face link that names
 * a commit. Branch links (`resolve/main`) are not; other hosts have no revision to pin and
 * rely on `sha256` alone, so they count as pinned.
 * @param {string} url
 */
export function revisionPinned(url) {
  const source = parseSource(url)
  return source.kind !== "hf" || COMMIT_RE.test(source.revision)
}

/**
 * The downloadable entries of one manifest: Blueprint `models` (each model's smaller
 * `alternatives` too, in the model's `path`) and LoRA `variants`. Entries with no URL are
 * placed by hand and have nothing to pin.
 * @param {Record<string, unknown>} manifest
 * @returns {Array<Record<string, unknown>>}
 */
export function downloadEntries(manifest) {
  const models = Array.isArray(manifest.models) ? manifest.models : []
  const list = [
    ...models.flatMap((model) => [
      model,
      ...(Array.isArray(model?.alternatives) ? model.alternatives : []).map(
        (alt) => ({ ...alt, path: model.path })
      ),
    ]),
    ...(Array.isArray(manifest.variants) ? manifest.variants : []),
  ]
  return list.filter((e) => typeof e?.url === "string" && e.url.trim() !== "")
}

/**
 * `entry` with `url` and `sha256` set from `pinned`, `sha256` placed right after `url` so
 * manifests read in order.
 * @param {Record<string, unknown>} entry
 * @param {{ url: string, sha256: string }} pinned
 */
function withPin(entry, pinned) {
  const out = {}
  for (const [key, value] of Object.entries(entry)) {
    if (key === "sha256") continue
    if (key === "url") {
      out.url = pinned.url
      out.sha256 = pinned.sha256
    } else {
      out[key] = value
    }
  }
  return out
}

/**
 * What a host says one download link pins: the link to keep (a Hugging Face link moved to
 * a commit) and the SHA-256 of the file it serves. `latest` asks for the repo's newest
 * commit instead of the revision the link names.
 * @typedef {(url: string, options: { latest: boolean }) => Promise<{ url: string, sha256: string }>} Lookup
 */

/**
 * Pin each downloadable entry of `manifest` with `lookup` (a Blueprint model's smaller
 * `alternatives` included).
 *
 * - By default only entries that need it are looked up: no `sha256` yet, or a Hugging Face
 *   branch link. A branch link moves to the commit it points at now, and keeps its pinned
 *   hash only if the file there still has it; otherwise this throws, because the file
 *   changed upstream and its new bytes should be checked and pinned with `refresh`.
 * - `verify` looks every entry up at the link it names and throws on a hash that differs.
 * - `refresh` moves every Hugging Face link to its repo's latest commit and takes whatever
 *   hash the host reports (after an upstream change).
 * @param {Record<string, unknown>} manifest
 * @param {Lookup} lookup
 * @param {{ refresh?: boolean, verify?: boolean }} [options]
 * @returns {Promise<{ manifest: Record<string, unknown>, changed: string[] }>} the updated
 *   manifest and the (old) URLs whose link or hash changed
 */
export async function pinManifest(
  manifest,
  lookup,
  { refresh = false, verify = false } = {}
) {
  const changed = []
  const pin = async (entry) => {
    if (typeof entry?.url !== "string" || entry.url.trim() === "") return entry
    const url = entry.url.trim()
    const pinnedHash = SHA256_RE.test(entry.sha256 ?? "") ? entry.sha256 : null
    if (!refresh && !verify && pinnedHash && revisionPinned(url)) return entry
    const pinned = await lookup(url, { latest: refresh })
    if (!refresh && pinnedHash && pinned.sha256 !== pinnedHash) {
      throw new Error(
        `${pinned.url} serves SHA-256 ${pinned.sha256}, but the manifest pins ${pinnedHash}. ` +
          "The file changed upstream: check the new file, then run with --refresh to pin it."
      )
    }
    if (pinned.url === entry.url && pinned.sha256 === entry.sha256) return entry
    changed.push(entry.url)
    return withPin(entry, pinned)
  }
  /** `entry` pinned, and each of its smaller `alternatives` (Blueprint models). */
  const pinWithAlternatives = async (entry) => {
    const pinned = await pin(entry)
    if (!Array.isArray(pinned?.alternatives)) return pinned
    const alternatives = []
    for (const alt of pinned.alternatives) alternatives.push(await pin(alt))
    return { ...pinned, alternatives }
  }
  const out = { ...manifest }
  for (const key of ["models", "variants"]) {
    if (!Array.isArray(manifest[key])) continue
    out[key] = []
    for (const entry of manifest[key]) {
      out[key].push(await pinWithAlternatives(entry))
    }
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

function civitaiHeaders() {
  const key = process.env.CIVITAI_API_KEY?.trim()
  return key ? { authorization: `Bearer ${key}` } : {}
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

/** Model info for `repo` at `revision` (`null`: the default branch), with LFS hashes. */
function hfRepoInfo(repo, revision) {
  const key = `${repo}@${revision ?? ""}`
  if (!hfRepoCache.has(key)) {
    // Model info (with LFS blobs) is public even for gated repos. A renamed repo redirects,
    // and `id` in the answer is its current name.
    const at = revision ? `/revision/${encodeURIComponent(revision)}` : ""
    const api = `https://huggingface.co/api/models/${repo}${at}?blobs=true`
    hfRepoCache.set(key, getJson(api, hfHeaders()))
  }
  return hfRepoCache.get(key)
}

async function hfPin(source, url, latest) {
  const info = await hfRepoInfo(source.repo, latest ? null : source.revision)
  const commit = info.sha
  if (!COMMIT_RE.test(commit ?? ""))
    throw new Error(`Hugging Face gave no commit for ${source.repo}`)
  const file = (info.siblings ?? []).find((s) => s.rfilename === source.path)
  if (!file)
    throw new Error(`${source.path} is not in ${source.repo}@${commit}`)
  const pinned = hfResolveUrl(
    { repo: info.id ?? source.repo, revision: commit, path: source.path },
    new URL(url).search
  )
  return {
    url: pinned,
    sha256: file.lfs?.sha256 ?? (await hashByDownload(pinned)),
  }
}

async function civitaiSha256(source) {
  const info = await getJson(
    `https://civitai.com/api/v1/model-versions/${source.versionId}`,
    civitaiHeaders()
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
 * The pinned link for `url` and the SHA-256 of the file it serves, from the host's metadata
 * where it has one. A Hugging Face link moves to the commit its revision names now (or the
 * repo's latest commit with `latest`); other links stay as they are.
 * @type {Lookup}
 */
export async function lookupPin(url, { latest = false } = {}) {
  const source = parseSource(url)
  const pinned =
    source.kind === "hf"
      ? await hfPin(source, url, latest)
      : {
          url,
          sha256:
            source.kind === "civitai"
              ? await civitaiSha256(source)
              : source.kind === "github"
                ? await githubSha256(source, url)
                : await hashByDownload(url),
        }
  if (!SHA256_RE.test(pinned.sha256))
    throw new Error(`bad SHA-256 for ${url}: ${pinned.sha256}`)
  return pinned
}

/** Look each distinct URL up once, however many manifests share it. */
function memo(lookup) {
  const cache = new Map()
  return (url, options) => {
    const key = `${options.latest ? "latest" : "named"} ${url}`
    if (!cache.has(key)) cache.set(key, lookup(url, options))
    return cache.get(key)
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
  const check = argv.includes("--check")
  const refresh = argv.includes("--refresh") && !check
  if (urls.length > 0) {
    for (const url of urls) {
      const pinned = await lookupPin(url, { latest: refresh })
      console.log(`${pinned.sha256}  ${pinned.url}`)
    }
    return 0
  }
  const lookup = memo(lookupPin)
  let failed = 0
  const shared = []
  for (const file of manifestPaths(root, CONTENT_DIRS)) {
    const rel = file.slice(root.length + 1).replaceAll("\\", "/")
    const manifest = JSON.parse(readFileSync(file, "utf8"))
    let result
    try {
      result = await pinManifest(manifest, lookup, { refresh, verify: check })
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
        console.error(
          `${rel}: ${url} needs pinning (no sha256, or not a commit link)`
        )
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
  console.log(
    check ? "Every link is pinned and every hash matches upstream." : "Done."
  )
  return 0
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  process.exitCode = await main(process.argv.slice(2))
}
