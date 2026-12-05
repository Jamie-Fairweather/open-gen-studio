/**
 * Finds Markdown links that point at files missing from the repo, so docs can't link to a
 * moved or never-written file (like a root `lib/` that is really `frontend/lib/`).
 *
 * Only relative links are checked: web links, `mailto:` and same-page `#anchors` are
 * skipped, and a `#fragment` or `?query` on a file link is ignored. Fenced code blocks and
 * inline code are not links, so they are skipped too.
 */
import { execFileSync } from "node:child_process"
import { existsSync, readFileSync } from "node:fs"
import { dirname, join, resolve } from "node:path"

/**
 * Folders of Markdown files whose links are frozen at an old commit on purpose. An audit
 * cites code as it was when the audit ran, so its links break as the code moves on.
 */
export const SNAPSHOT_DOCS = ["docs/audit/"]

/**
 * Current docs inside a snapshot folder, checked like any other doc: the index that lists
 * the snapshots links to live pages, which can move.
 */
export const SNAPSHOT_INDEXES = ["docs/audit/README.md"]

/**
 * Whether a doc's links are skipped because it is a dated snapshot.
 * @param {string} file Repo-relative path with forward slashes.
 * @returns {boolean}
 */
export function isSnapshotDoc(file) {
  return (
    SNAPSHOT_DOCS.some((dir) => file.startsWith(dir)) &&
    !SNAPSHOT_INDEXES.includes(file)
  )
}

/**
 * Relative link targets in a Markdown text, in order, with their 1-based line numbers.
 * Covers inline links and images (`[text](target)`, `![alt](target "title")`) and
 * reference definitions (`[id]: target`).
 * @param {string} text Markdown source.
 * @returns {{ line: number, target: string }[]}
 */
export function relativeLinks(text) {
  const links = []
  let fence = null
  text.split(/\r?\n/).forEach((raw, i) => {
    const marker = raw.match(/^\s*(`{3,}|~{3,})/)
    if (marker) {
      if (fence == null) fence = marker[1][0]
      else if (marker[1][0] === fence) fence = null
      return
    }
    if (fence != null) return
    const line = raw.replace(/`[^`]*`/g, "")
    const targets = []
    for (const m of line.matchAll(
      /!?\[[^\]]*\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)/g
    )) {
      targets.push(m[1])
    }
    const def = line.match(/^\s*\[[^\]]+\]:\s*<?(\S+?)>?(?:\s|$)/)
    if (def) targets.push(def[1])
    for (const target of targets) {
      if (isExternal(target)) continue
      links.push({ line: i + 1, target })
    }
  })
  return links
}

function isExternal(target) {
  return /^[a-z][a-z0-9+.-]*:/i.test(target) || target.startsWith("#")
}

/**
 * The file path a relative link points at, from the Markdown file that holds it.
 * @param {string} root Repo root.
 * @param {string} file Repo-relative path of the Markdown file.
 * @param {string} target Link target as written.
 * @returns {string} Absolute path.
 */
export function linkPath(root, file, target) {
  const path = decodeURIComponent(target.replace(/[?#].*$/, ""))
  if (path.startsWith("/")) return join(root, path)
  return resolve(root, dirname(file), path)
}

/**
 * Every relative link in `files` whose target is missing.
 * @param {string} root Repo root.
 * @param {string[]} files Repo-relative Markdown paths.
 * @param {(path: string) => boolean} [exists] File check (tests pass a fake).
 * @param {(path: string) => string} [read] File reader (tests pass a fake).
 * @returns {{ file: string, line: number, target: string }[]}
 */
export function brokenLinks(
  root,
  files,
  exists = existsSync,
  read = (path) => readFileSync(path, "utf8")
) {
  const broken = []
  for (const file of files) {
    for (const { line, target } of relativeLinks(read(join(root, file)))) {
      if (!exists(linkPath(root, file, target))) {
        broken.push({ file, line, target })
      }
    }
  }
  return broken
}

/**
 * Tracked Markdown files to check: everything git knows except snapshot docs (their
 * index is still checked).
 * @param {string} root Repo root.
 * @returns {string[]}
 */
export function trackedDocs(root) {
  return execFileSync("git", ["ls-files", "-z", "--", "*.md"], {
    cwd: root,
    encoding: "utf8",
  })
    .split("\0")
    .filter(Boolean)
    .filter((file) => !isSnapshotDoc(file))
}
