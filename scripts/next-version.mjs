/**
 * Work out what a release workflow should release, from Conventional Commits and the
 * release tags. `.github/workflows/release-rc.yml` and `release.yml` run it.
 *
 *   bun scripts/next-version.mjs --channel rc|stable [--override <X.Y.Z>]
 *
 * It prints `key=value` lines for `$GITHUB_OUTPUT`:
 *
 *   action   `release` (bump, commit, tag and build `version`), `resume` (HEAD is already the
 *            release commit for `version`, tagged by an earlier run: build it again), or `skip`
 *   version  e.g. `0.3.0-rc.2` (rc) or `0.3.0` (stable); empty when skipping
 *   since    the release tag the notes start after (empty for the whole history)
 *   reason   why it skips, in plain words
 *
 * The rules (docs/contributing/release-version.md):
 * - The next stable base comes from the commits since the last stable tag `vA.B.C`: any
 *   `feat` makes the next minor; only `fix`/`perf`/other the next patch; a breaking change
 *   (`!` or a `BREAKING CHANGE:` footer) the next minor below 1.0 and the next major from 1.0.
 * - `rc` releases `<base>-rc.N`, N one above the highest existing `v<base>-rc.N`.
 * - `stable` releases the base, normally the base of the newest RC tag on the merged commit.
 * - Both keep the base of the newest merged RC since the last release when it is higher than
 *   the commits say (it was overridden), so an override holds until it is released.
 * - Merge commits and the bot's own `chore(release): …` commits don't count, so there is
 *   nothing to release until real work lands after the last tag.
 */
import { execFileSync } from "node:child_process"
import { resolve } from "node:path"
import { parseSemver } from "./release-version.mjs"

/** A release tag the workflows make: `vX.Y.Z` or `vX.Y.Z-rc.N`. */
const RELEASE_TAG_RE = /^v(\d+\.\d+\.\d+)(?:-rc\.(\d+))?$/

/** A Conventional Commit header: `type(scope)!: description`. */
const HEADER_RE = /^(\w+)(?:\(([^)]*)\))?(!)?:\s*(.+)$/

/** The footer that marks a breaking change (either spelling the spec allows). */
const BREAKING_FOOTER_RE = /^BREAKING[ -]CHANGE:/m

/** The subject of the commit the workflows make for a release. */
const RELEASE_COMMIT_RE = /^chore\(release\):/

/**
 * @typedef {{ subject: string, body: string }} Commit
 * @typedef {{ tag: string, version: string, base: string, rc: number | null }} ReleaseTag
 * @typedef {"rc" | "stable"} Channel
 * @typedef {{ action: "release" | "resume", version: string, since: string | null }
 *   | { action: "skip", reason: string }} Plan
 */

/**
 * Parse a commit subject as a Conventional Commit.
 * @param {Commit} commit
 * @returns {{ type: string, scope: string | null, breaking: boolean, description: string } | null}
 *   null when the subject isn't a Conventional Commit
 */
export function parseCommit({ subject, body }) {
  const m = HEADER_RE.exec(subject.trim())
  if (!m) return null
  return {
    type: m[1].toLowerCase(),
    scope: m[2] ?? null,
    breaking: m[3] === "!" || BREAKING_FOOTER_RE.test(body ?? ""),
    description: m[4].trim(),
  }
}

/**
 * Whether a commit is work worth releasing: not a merge and not the bot's release commit.
 * @param {Commit} commit
 * @returns {boolean}
 */
export function isReleasable({ subject }) {
  return !RELEASE_COMMIT_RE.test(subject) && !/^Merge\b/.test(subject)
}

/**
 * How far the commits move the version.
 * @param {Commit[]} commits
 * @returns {"major" | "minor" | "patch" | null} null when nothing releasable is among them
 */
export function bumpKind(commits) {
  let kind = null
  for (const commit of commits.filter(isReleasable)) {
    const parsed = parseCommit(commit)
    if (parsed?.breaking) return "major"
    if (parsed?.type === "feat") kind = "minor"
    else kind ??= "patch"
  }
  return kind
}

/**
 * The next stable version after `last` for the given commits.
 * @param {string} last the last stable version, e.g. `0.2.2`
 * @param {Commit[]} commits the commits since it
 * @returns {string | null} e.g. `0.3.0`, or null when nothing is releasable
 */
export function nextBase(last, commits) {
  const kind = bumpKind(commits)
  if (!kind) return null
  const { major, minor, patch } = parseSemver(last)
  // Below 1.0 a breaking change only moves the minor (SemVer item 4).
  if (kind === "major" && major >= 1) return `${major + 1}.0.0`
  if (kind === "major" || kind === "minor") return `${major}.${minor + 1}.0`
  return `${major}.${minor}.${patch + 1}`
}

/**
 * Compare two SemVer versions by precedence.
 * @param {string} a
 * @param {string} b
 * @returns {number} below 0 when a < b, 0 when equal, above 0 when a > b
 */
export function compareVersions(a, b) {
  const x = parseSemver(a)
  const y = parseSemver(b)
  for (const part of /** @type {const} */ (["major", "minor", "patch"])) {
    if (x[part] !== y[part]) return x[part] - y[part]
  }
  // A version without a pre-release ranks above any pre-release of it.
  if (!x.prerelease.length || !y.prerelease.length) {
    return y.prerelease.length - x.prerelease.length
  }
  const n = Math.max(x.prerelease.length, y.prerelease.length)
  for (let i = 0; i < n; i += 1) {
    const p = x.prerelease[i]
    const q = y.prerelease[i]
    if (p === undefined) return -1
    if (q === undefined) return 1
    if (p === q) continue
    const pn = /^\d+$/.test(p)
    const qn = /^\d+$/.test(q)
    if (pn && qn) return Number(p) - Number(q)
    if (pn !== qn) return pn ? -1 : 1
    return p < q ? -1 : 1
  }
  return 0
}

/**
 * The workflows' release tags among `tags`, newest first. Other tags are ignored.
 * @param {string[]} tags tag names
 * @returns {ReleaseTag[]}
 */
export function releaseTags(tags) {
  const found = []
  for (const tag of tags) {
    const m = RELEASE_TAG_RE.exec(tag.trim())
    if (!m) continue
    found.push({
      tag: tag.trim(),
      version: tag.trim().slice(1),
      base: m[1],
      rc: m[2] === undefined ? null : Number(m[2]),
    })
  }
  return found.sort((a, b) => compareVersions(b.version, a.version))
}

/**
 * The RC number after the highest existing `v<base>-rc.N`.
 * @param {string} base e.g. `0.3.0`
 * @param {string[]} tags every tag in the repo
 * @returns {number} 1 when there is none yet
 */
export function nextRcNumber(base, tags) {
  const used = releaseTags(tags)
    .filter((t) => t.base === base && t.rc !== null)
    .map((t) => /** @type {number} */ (t.rc))
  return used.length ? Math.max(...used) + 1 : 1
}

/**
 * Refuse an override that isn't a plain release version above the last stable one.
 * @param {string} override e.g. `0.4.0`
 * @param {string | null} lastStable
 * @throws {Error} saying what's wrong
 */
function checkOverride(override, lastStable) {
  if (parseSemver(override).prerelease.length || override.includes("+")) {
    throw new Error(
      `The version override ${override} must be a plain X.Y.Z (the workflow adds -rc.N itself).`
    )
  }
  if (lastStable && compareVersions(override, lastStable) <= 0) {
    throw new Error(
      `The version override ${override} must be above the last release ${lastStable}.`
    )
  }
}

/**
 * Work out what to release.
 * @param {{
 *   channel: Channel,
 *   allTags: string[],
 *   mergedTags: string[],
 *   headTags: string[],
 *   commitsSince: (tag: string | null) => Commit[],
 *   override?: string,
 * }} input
 *   `allTags`: every tag in the repo. `mergedTags`: the tags reachable from HEAD.
 *   `headTags`: the tags on HEAD itself. `commitsSince(tag)`: the non-merge commits after
 *   `tag` up to HEAD (the whole history for null). `override`: a base version to use instead.
 * @returns {Plan}
 * @throws {Error} when the override is wrong, or the version to release is already tagged
 */
export function planRelease({
  channel,
  allTags,
  mergedTags,
  headTags,
  commitsSince,
  override = "",
}) {
  const isChannelTag = (t) => (channel === "rc" ? t.rc !== null : t.rc === null)
  const merged = releaseTags(mergedTags)
  const stable = merged.filter((t) => t.rc === null)
  const lastStable = stable[0]?.version ?? null

  // An earlier run already committed and tagged HEAD: build that version again.
  const resumed = releaseTags(headTags).find(isChannelTag)
  if (resumed) {
    if (override) {
      throw new Error(
        `HEAD is already the release commit for ${resumed.version}, so the override ${override} ` +
          `can't apply. Push new commits first, or re-run without an override to rebuild ${resumed.version}.`
      )
    }
    const earlier = (channel === "rc" ? merged : stable).find(
      (t) => compareVersions(t.version, resumed.version) < 0
    )
    return {
      action: "resume",
      version: resumed.version,
      since: earlier?.tag ?? null,
    }
  }

  // On rc, any release tag (RC or stable) ends the last release; on main, the last stable one.
  const since = (channel === "rc" ? merged : stable)[0]?.tag ?? null
  if (!commitsSince(since).some(isReleasable)) {
    return {
      action: "skip",
      reason: since
        ? `Nothing to release: no new commits since ${since}.`
        : "Nothing to release: no commits yet.",
    }
  }

  let base
  if (override) {
    checkOverride(override, lastStable)
    base = override
  } else {
    const fromCommits = nextBase(
      lastStable ?? "0.0.0",
      commitsSince(stable[0]?.tag ?? null)
    )
    if (!fromCommits) {
      throw new Error(
        `There are new commits since ${since}, but none since the last release ${lastStable}. ` +
          `Run the workflow by hand with a version override.`
      )
    }
    // Keep the base of the newest RC since the last release when it is higher (an earlier
    // override): later RCs stay on it and main releases it. Never less than the commits say.
    const rc = merged.find(
      (t) =>
        t.rc !== null &&
        (!lastStable || compareVersions(t.base, lastStable) > 0)
    )
    base =
      rc && compareVersions(rc.base, fromCommits) > 0 ? rc.base : fromCommits
  }

  const all = releaseTags(allTags)
  if (all.some((t) => t.rc === null && t.base === base)) {
    throw new Error(
      `v${base} already exists, so it can't be released again. ` +
        `Run the workflow by hand with a higher version override, or delete the stray tag.`
    )
  }
  const version =
    channel === "rc" ? `${base}-rc.${nextRcNumber(base, allTags)}` : base
  return { action: "release", version, since }
}

/**
 * Format a plan as `key=value` lines for `$GITHUB_OUTPUT`.
 * @param {Plan} plan
 * @returns {string}
 */
export function formatPlan(plan) {
  const fields =
    plan.action === "skip"
      ? { action: "skip", version: "", since: "", reason: plan.reason }
      : {
          action: plan.action,
          version: plan.version,
          since: plan.since ?? "",
          reason: "",
        }
  return Object.entries(fields)
    .map(([k, v]) => `${k}=${v}`)
    .join("\n")
}

/**
 * Run git in the repo and return its output.
 * @param {string[]} args
 * @returns {string}
 */
function git(args) {
  return execFileSync("git", args, { encoding: "utf8", maxBuffer: 64 << 20 })
}

/**
 * The non-merge commits after `since` up to HEAD.
 * @param {string | null} since a tag or commit, or null for the whole history
 * @returns {Commit[]} newest first
 */
export function gitCommits(since) {
  const range = since ? `${since}..HEAD` : "HEAD"
  return git(["log", "--no-merges", "--format=%s%x1f%b%x1e", range])
    .split("\x1e")
    .map((entry) => entry.replace(/^\r?\n/, ""))
    .filter((entry) => entry.trim())
    .map((entry) => {
      const [subject, body = ""] = entry.split("\x1f")
      return { subject: subject.trim(), body: body.trim() }
    })
}

/**
 * The `v*` tags git knows, optionally only those reachable from or on HEAD.
 * @param {"--merged" | "--points-at" | null} filter
 * @returns {string[]}
 */
function gitTags(filter) {
  const args = ["tag", "--list", "v*"]
  if (filter) args.push(filter, "HEAD")
  return git(args).split(/\r?\n/).filter(Boolean)
}

/**
 * Read `--name value` from the arguments.
 * @param {string[]} args
 * @param {string} name
 * @returns {string | undefined}
 */
function option(args, name) {
  const i = args.indexOf(name)
  return i >= 0 ? args[i + 1] : undefined
}

/**
 * Run the CLI.
 * @param {string[]} args command-line arguments
 * @returns {number} exit code
 */
function main(args) {
  const channel = option(args, "--channel")
  if (channel !== "rc" && channel !== "stable") {
    console.error(
      "Usage: bun scripts/next-version.mjs --channel rc|stable [--override <X.Y.Z>]"
    )
    return 2
  }
  try {
    const plan = planRelease({
      channel,
      allTags: gitTags(null),
      mergedTags: gitTags("--merged"),
      headTags: gitTags("--points-at"),
      commitsSince: gitCommits,
      override: (option(args, "--override") ?? "").trim(),
    })
    console.log(formatPlan(plan))
    return 0
  } catch (e) {
    console.error(e instanceof Error ? e.message : String(e))
    return 1
  }
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  process.exitCode = main(process.argv.slice(2))
}
