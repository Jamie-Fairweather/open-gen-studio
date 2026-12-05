/**
 * Work out which halves of CI a run needs, from the files it changes.
 * `.github/workflows/ci.yml` runs it in its `changes` job.
 *
 *   bun scripts/ci-changes.mjs --event <github.event_name> [--ref <github.ref>]
 *                              [--base <sha>] [--head <sha>]
 *
 * `--base` is the pull request's base commit; the changed files are the diff from where the
 * PR branched off it up to `--head` (HEAD by default; pass a commit to try the rules on
 * past changes). It prints `key=value` lines for `$GITHUB_OUTPUT`:
 *
 *   rust      run the Rust job: clippy, cargo fmt and the Rust tests
 *   frontend  run the frontend job: typecheck, ESLint and Vitest
 *   ipc       run `ipc:check` (in the Rust job), because one side of the bindings changed
 *   reason    why, in plain words
 *
 * Everything runs (all three `true`) for a push (CI only runs on pushes to `main`, where
 * releases come from), a run by hand (`workflow_dispatch`), any other event, a missing or
 * all-zero base, a base HEAD doesn't contain, a change to this script or to ci.yml, a
 * change to `package.json`'s scripts, and a file no rule below knows. Any other
 * `package.json` change runs only the frontend (plus `ipc` for a Prettier bump): see
 * {@link packageJsonGroups}. The Prettier, version and doc-link checks don't depend on
 * this: ci.yml runs them on every run.
 */
import { execFileSync } from "node:child_process"
import { resolve } from "node:path"

/** The CI groups a changed file can turn on. */
export const GROUPS = ["rust", "frontend", "ipc"]

/**
 * Which groups each changed file turns on. The first rule whose pattern matches the path
 * wins. `**` matches across folders, `*` within one, and `{a,b}` either. Files that match
 * no rule run everything, so a new kind of file can't skip checks by accident.
 *
 * Keep these in step with what each check reads: a Rust test or tauri-build that reads a
 * file outside `backend/` needs a `rust` rule for it, and a Vitest test that does needs a
 * `frontend` rule.
 * @type {{ pattern: string, groups: string[] }[]}
 */
export const RULES = [
  // The gate itself: a broken rule must not be able to hide its own breakage.
  { pattern: ".github/workflows/ci.yml", groups: GROUPS },
  { pattern: "scripts/ci-changes{,.test}.mjs", groups: GROUPS },
  // Its scripts drive both halves (`lint:rust`, `test:rust`, `ipc:types`, `test`…).
  // `decide` narrows this down by comparing the two versions (packageJsonGroups).
  { pattern: "package.json", groups: GROUPS },
  // Line endings for every file.
  { pattern: ".gitattributes", groups: GROUPS },

  // Release notes: Vitest reads them (release-manifest.test.mjs), and the release
  // workflows need them.
  { pattern: "docs/release-notes/**", groups: ["frontend"] },
  // Other docs: no build or test reads them. The doc-link and Blueprint-table tests do,
  // and ci.yml runs those on every run.
  { pattern: "**/*.md", groups: [] },
  { pattern: "docs/**", groups: [] },
  { pattern: "LICENSE", groups: [] },

  // Rust. The `ipc:check` bindings come from the code and the crate versions (Specta).
  { pattern: "backend/src/**", groups: ["rust", "ipc"] },
  { pattern: "backend/Cargo.{toml,lock}", groups: ["rust", "ipc"] },
  // Read by tauri-build and by a Vitest test (visual-consistency).
  { pattern: "backend/tauri.conf.json", groups: ["rust", "frontend"] },
  { pattern: "backend/**", groups: ["rust"] },
  { pattern: "rust-toolchain.toml", groups: ["rust"] },
  { pattern: "scripts/test-rust.mjs", groups: ["rust"] },
  // Official Blueprints and LoRA packs: tauri-build bundles them, and both Rust and
  // Vitest tests read the manifests.
  { pattern: "content/**", groups: ["rust", "frontend"] },

  // Frontend.
  { pattern: "frontend/lib/generated/**", groups: ["frontend", "ipc"] },
  { pattern: "frontend/**", groups: ["frontend"] },
  { pattern: "scripts/**", groups: ["frontend"] },
  {
    pattern: "{bun.lock,tsconfig*.json,eslint.config.*,vitest.config.*}",
    groups: ["frontend"],
  },
  // Vitest checks the release workflows (release-workflows.test.mjs) and the MSIX
  // manifest's version (release-version.test.mjs).
  { pattern: ".github/workflows/**", groups: ["frontend"] },
  { pattern: "packaging/**", groups: ["frontend"] },

  // Nothing CI builds or tests: images, editor and local-hook settings, and config that
  // only the Prettier check (run every time) or GitHub reads.
  { pattern: "**/*.{png,jpg,jpeg,gif,webp,svg,ico}", groups: [] },
  { pattern: "branding/**", groups: [] },
  {
    pattern:
      "{.github/dependabot.yml,.gitignore,.graphifyignore,.prettierignore,.prettierrc,commitlint.config.js}",
    groups: [],
  },
  { pattern: "{.husky,.vscode,.impeccable}/**", groups: [] },
]

/**
 * Turn a rule pattern into an anchored regular expression.
 * @param {string} pattern e.g. `backend/**` or `**\/*.{png,svg}`
 * @returns {RegExp}
 */
export function globToRegExp(pattern) {
  let re = ""
  let braces = 0
  for (let i = 0; i < pattern.length; i++) {
    const c = pattern[i]
    if (c === "*" && pattern[i + 1] === "*") {
      // `**/` is zero or more folders; a bare `**` is anything.
      if (pattern[i + 2] === "/") {
        re += "(?:.*/)?"
        i += 2
      } else {
        re += ".*"
        i += 1
      }
    } else if (c === "*") re += "[^/]*"
    else if (c === "{") {
      braces += 1
      re += "(?:"
    } else if (c === "}" && braces > 0) {
      braces -= 1
      re += ")"
    } else if (c === "," && braces > 0) re += "|"
    else re += c.replace(/[.+?^$()|[\]\\]/g, "\\$&")
  }
  return new RegExp(`^${re}$`)
}

const COMPILED = RULES.map((rule) => ({
  ...rule,
  re: globToRegExp(rule.pattern),
}))

/**
 * The groups one changed file turns on, or `null` when no rule knows it.
 * @param {string} file repo-relative path with forward slashes
 * @returns {string[] | null}
 */
export function groupsFor(file) {
  const rule = COMPILED.find((r) => r.re.test(file))
  return rule ? rule.groups : null
}

/**
 * @typedef {object} Decision
 * @property {boolean} rust
 * @property {boolean} frontend
 * @property {boolean} ipc
 * @property {string} reason
 */

/**
 * Run everything, and say why.
 * @param {string} reason
 * @returns {Decision}
 */
function everything(reason) {
  return { rust: true, frontend: true, ipc: true, reason }
}

/**
 * Whether a package is Prettier or one of its plugins.
 * @param {string} name
 * @returns {boolean}
 */
function isPrettier(name) {
  return name === "prettier" || /(^|\/)prettier-plugin-/.test(name)
}

/**
 * The Prettier packages a `package.json` asks for, with their version ranges.
 * @param {Record<string, unknown>} pkg
 * @returns {string} a stable text to compare
 */
function prettierVersions(pkg) {
  const found = []
  for (const field of [
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
    "overrides",
    "resolutions",
  ]) {
    const deps = pkg[field]
    if (deps == null || typeof deps !== "object") continue
    for (const [name, range] of Object.entries(deps)) {
      if (isPrettier(name))
        found.push(`${field}:${name}@${JSON.stringify(range)}`)
    }
  }
  return found.sort().join("\n")
}

/**
 * Which groups a `package.json` change needs, from its text before and after.
 *
 * - The `scripts` changed (they drive both halves), or either side is missing or not
 *   valid JSON: everything.
 * - Prettier or a Prettier plugin changed: `frontend` and `ipc`, because `ipc:check`
 *   formats the bindings with Prettier.
 * - Anything else (dependency bumps, mostly): `frontend` only. The Rust job installs
 *   packages only to run Prettier on the bindings.
 * @param {string | null} before the file where the PR branched off its base
 * @param {string | null} after the file at HEAD
 * @returns {string[]}
 */
export function packageJsonGroups(before, after) {
  let old
  let now
  try {
    old = JSON.parse(before ?? "")
    now = JSON.parse(after ?? "")
  } catch {
    return GROUPS
  }
  if (
    old == null ||
    now == null ||
    typeof old !== "object" ||
    typeof now !== "object"
  ) {
    return GROUPS
  }
  if (JSON.stringify(old.scripts) !== JSON.stringify(now.scripts)) return GROUPS
  if (prettierVersions(old) !== prettierVersions(now))
    return ["frontend", "ipc"]
  return ["frontend"]
}

/**
 * Which groups a set of changed files needs.
 * @param {string[]} files repo-relative paths with forward slashes
 * @param {Record<string, string[]>} [groupsByFile] groups for files whose contents
 *   were compared, used instead of their rule
 * @returns {Decision}
 */
export function classify(files, groupsByFile = {}) {
  const groupsOf = (file) =>
    Object.hasOwn(groupsByFile, file) ? groupsByFile[file] : groupsFor(file)
  const unknown = files.filter((file) => groupsOf(file) == null)
  if (unknown.length > 0) {
    const more = unknown.length > 5 ? ` and ${unknown.length - 5} more` : ""
    return everything(`no rule for ${unknown.slice(0, 5).join(", ")}${more}`)
  }
  const on = new Set(files.flatMap((file) => groupsOf(file)))
  const decision = {
    rust: on.has("rust"),
    frontend: on.has("frontend"),
    ipc: on.has("ipc"),
  }
  const names = GROUPS.filter((group) => decision[group])
  const count = `${files.length} changed file${files.length === 1 ? "" : "s"}`
  return {
    ...decision,
    reason:
      names.length > 0
        ? `${count} need ${names.join(", ")}`
        : `${count}, none that a build or test reads`,
  }
}

/**
 * @typedef {object} Git
 * @property {(sha: string) => boolean} hasCommit whether the commit is in the clone
 * @property {(sha: string) => boolean} isAncestor whether HEAD contains the commit
 * @property {(sha: string) => string[]} changedFiles files changed from where HEAD
 *   branched off the commit up to HEAD
 * @property {(sha: string, path: string) => { before: string | null, after: string | null }} fileChange
 *   a file's text where HEAD branched off the commit and at HEAD (`null` where it
 *   doesn't exist)
 */

/**
 * Decide what a CI run needs.
 * @param {{ event: string, ref: string, base?: string, git: Git }} input
 * @returns {Decision}
 */
export function decide({ event, ref, base = "", git }) {
  if (event === "workflow_dispatch") return everything("run by hand")
  if (event === "push") {
    return everything(
      ref === "refs/heads/main"
        ? "push to main, where releases come from"
        : `push to ${ref}`
    )
  }
  if (event !== "pull_request") return everything(`${event || "unknown"} event`)
  if (!/^[0-9a-f]{7,64}$/i.test(base) || /^0+$/.test(base)) {
    return everything("no base commit to compare with")
  }
  if (!git.hasCommit(base) || !git.isAncestor(base)) {
    return everything(`base ${base} is not part of HEAD's history`)
  }
  const files = git.changedFiles(base)
  /** @type {Record<string, string[]>} */
  const groupsByFile = {}
  if (files.includes("package.json")) {
    const { before, after } = git.fileChange(base, "package.json")
    groupsByFile["package.json"] = packageJsonGroups(before, after)
  }
  return classify(files, groupsByFile)
}

/**
 * Format a decision as `key=value` lines for `$GITHUB_OUTPUT`.
 * @param {Decision} decision
 * @returns {string}
 */
export function formatDecision(decision) {
  return [
    `rust=${decision.rust}`,
    `frontend=${decision.frontend}`,
    `ipc=${decision.ipc}`,
    `reason=${decision.reason.replace(/\r?\n/g, " ")}`,
  ].join("\n")
}

/**
 * Whether a git command succeeds.
 * @param {string[]} args
 * @returns {boolean}
 */
function gitOk(args) {
  try {
    execFileSync("git", args, { stdio: "ignore" })
    return true
  } catch {
    return false
  }
}

/**
 * A file's text at a commit, or `null` when it isn't there.
 * @param {string} rev
 * @param {string} path
 * @returns {string | null}
 */
function gitShow(rev, path) {
  try {
    return execFileSync("git", ["show", `${rev}:${path}`], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
      maxBuffer: 64 << 20,
    })
  } catch {
    return null
  }
}

/**
 * The repo in the current folder, through the git CLI, with `head` standing in for HEAD.
 * @param {string} head a commit
 * @returns {Git}
 */
function realGit(head) {
  return {
    // `decide` only asks once HEAD contains the commit, so HEAD branched off the
    // commit itself.
    fileChange: (sha, path) => ({
      before: gitShow(sha, path),
      after: gitShow(head, path),
    }),
    hasCommit: (sha) => gitOk(["cat-file", "-e", `${sha}^{commit}`]),
    isAncestor: (sha) => gitOk(["merge-base", "--is-ancestor", sha, head]),
    // `--no-renames` lists both sides of a rename, so moving a file out of a folder
    // still counts as a change there.
    changedFiles: (sha) =>
      execFileSync(
        "git",
        ["diff", "--name-only", "--no-renames", "-z", `${sha}...${head}`],
        { encoding: "utf8", maxBuffer: 64 << 20 }
      )
        .split("\0")
        .filter(Boolean),
  }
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
  const event = option(args, "--event")
  const ref = option(args, "--ref") ?? ""
  if (!event) {
    console.error(
      "Usage: bun scripts/ci-changes.mjs --event <name> [--ref <ref>] [--base <sha>] [--head <sha>]"
    )
    return 2
  }
  try {
    const decision = decide({
      event,
      ref,
      base: (option(args, "--base") ?? "").trim(),
      git: realGit(option(args, "--head") || "HEAD"),
    })
    console.log(formatDecision(decision))
    return 0
  } catch (e) {
    console.error(e instanceof Error ? e.message : String(e))
    return 1
  }
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  process.exitCode = main(process.argv.slice(2))
}
