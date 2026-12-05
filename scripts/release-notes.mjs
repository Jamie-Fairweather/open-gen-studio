/**
 * The notes for a GitHub release and the in-app update dialog.
 *
 *   bun scripts/release-notes.mjs <version> [--since <tag>] [--out <file>]
 *
 * A release (`X.Y.Z`) uses docs/release-notes/X.Y.Z.md when it exists. Otherwise, and always
 * for a release candidate, the notes are made from the Conventional Commits after `--since`
 * (the whole history without it): Features and Fixes, in plain words, with scopes and PR
 * numbers left out. They are written to `--out`, or printed.
 */
import { existsSync, readFileSync, writeFileSync } from "node:fs"
import { join, resolve } from "node:path"
import { gitCommits, isReleasable, parseCommit } from "./next-version.mjs"
import { releaseNotesPath, updateNotes } from "./release-manifest.mjs"
import { parseSemver } from "./release-version.mjs"

/** Repo root, so the CLI works from any folder. */
const REPO_ROOT = resolve(import.meta.dirname, "..")

/** What the notes say when no commit is a feature or a fix. */
export const NO_USER_CHANGES = "Maintenance only: no user-facing changes."

/**
 * One commit as a notes line: the description, starting with a capital, without a trailing
 * PR number such as ` (#316)`.
 * @param {string} description the Conventional Commit description
 * @returns {string}
 */
export function noteLine(description) {
  const text = description.replace(/\s*\(#\d+\)\s*$/, "").trim()
  return text.charAt(0).toUpperCase() + text.slice(1)
}

/**
 * Release notes made from commits: breaking changes, features and fixes (`fix` and `perf`),
 * each once. Other commit types (chore, docs, ci, test, refactor…) are left out.
 * @param {{ subject: string, body: string }[]} commits newest first, as git log lists them
 * @returns {string} Markdown without a heading
 */
export function notesFromCommits(commits) {
  const groups = {
    "Breaking changes": [],
    Features: [],
    Fixes: [],
  }
  const seen = new Set()
  // Oldest first reads like a story of the release.
  for (const commit of [...commits].reverse().filter(isReleasable)) {
    const parsed = parseCommit(commit)
    if (!parsed) continue
    const group = parsed.breaking
      ? "Breaking changes"
      : parsed.type === "feat"
        ? "Features"
        : parsed.type === "fix" || parsed.type === "perf"
          ? "Fixes"
          : null
    if (!group) continue
    const line = noteLine(parsed.description)
    if (!line || seen.has(line)) continue
    seen.add(line)
    groups[group].push(line)
  }
  const sections = Object.entries(groups)
    .filter(([, lines]) => lines.length)
    .map(
      ([title, lines]) =>
        `## ${title}\n\n${lines.map((l) => `- ${l}`).join("\n")}`
    )
  return sections.length ? sections.join("\n\n") : NO_USER_CHANGES
}

/**
 * The notes for `version`: the written notes for a release when there are any, else notes
 * made from the commits.
 * @param {{ version: string, writtenNotes: string | null, commits: { subject: string, body: string }[] }} input
 *   `writtenNotes`: docs/release-notes/<version>.md, or null when it doesn't exist
 * @returns {string} Markdown without the version heading
 */
export function releaseNotes({ version, writtenNotes, commits }) {
  const prerelease = parseSemver(version).prerelease.length > 0
  const written = writtenNotes ? updateNotes(writtenNotes) : ""
  if (!prerelease && written) return written
  return notesFromCommits(commits)
}

/**
 * Run the CLI.
 * @param {string[]} args command-line arguments
 * @returns {number} exit code
 */
function main(args) {
  const version = args[0]
  if (!version || version.startsWith("-")) {
    console.error(
      "Usage: bun scripts/release-notes.mjs <version> [--since <tag>] [--out <file>]"
    )
    return 2
  }
  const option = (name) => {
    const i = args.indexOf(name)
    return i >= 0 ? args[i + 1] : undefined
  }
  try {
    const notesFile = join(REPO_ROOT, releaseNotesPath(version))
    const notes = releaseNotes({
      version,
      writtenNotes: existsSync(notesFile)
        ? readFileSync(notesFile, "utf8")
        : null,
      commits: gitCommits(option("--since") || null),
    })
    const out = option("--out")
    if (out) writeFileSync(resolve(out), `${notes}\n`)
    else console.log(notes)
    return 0
  } catch (e) {
    console.error(e instanceof Error ? e.message : String(e))
    return 1
  }
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  process.exitCode = main(process.argv.slice(2))
}
