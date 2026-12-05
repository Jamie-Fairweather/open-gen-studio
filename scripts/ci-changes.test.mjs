import { execFileSync } from "node:child_process"
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { dirname, join, resolve } from "node:path"
import { afterEach, describe, expect, it } from "vitest"
import {
  classify,
  decide,
  formatDecision,
  globToRegExp,
  groupsFor,
  packageJsonGroups,
} from "./ci-changes.mjs"

const BASE = "0123456789abcdef0123456789abcdef01234567"

/**
 * A fake git whose base is in HEAD's history and whose diff is `files`; `packageJson`
 * is `package.json` before and after (missing on both sides by default).
 */
function fakeGit(
  files,
  {
    hasCommit = true,
    isAncestor = true,
    packageJson = { before: null, after: null },
  } = {}
) {
  return {
    hasCommit: () => hasCommit,
    isAncestor: () => isAncestor,
    changedFiles: () => files,
    fileChange: (_sha, path) => {
      if (path !== "package.json") throw new Error(`unexpected read of ${path}`)
      return packageJson
    },
  }
}

/** A `package.json` text like the real one, with `change` applied on top. */
function packageJson(change = {}) {
  return JSON.stringify(
    {
      name: "open-gen-studio",
      version: "0.2.2",
      scripts: { test: "vitest run", "test:rust": "bun scripts/test-rust.mjs" },
      dependencies: { next: "16.2.6", react: "19.2.4" },
      devDependencies: {
        prettier: "^3.8.1",
        "prettier-plugin-tailwindcss": "^0.7.2",
        vitest: "^4.1.10",
      },
      ...change,
    },
    null,
    2
  )
}

/** `package.json` with these devDependencies changed or added. */
function withDevDependencies(bump) {
  return packageJson({
    devDependencies: { ...JSON.parse(packageJson()).devDependencies, ...bump },
  })
}

/** What a pull request changing `files` runs. */
function pr(files, git = fakeGit(files)) {
  const { rust, frontend, ipc } = decide({
    event: "pull_request",
    ref: "refs/pull/1/merge",
    base: BASE,
    git,
  })
  return { rust, frontend, ipc }
}

const NOTHING = { rust: false, frontend: false, ipc: false }
const EVERYTHING = { rust: true, frontend: true, ipc: true }
const EVERYTHING_GROUPS = ["rust", "frontend", "ipc"]

describe("globToRegExp", () => {
  it.each([
    ["backend/**", "backend/src/lib.rs", true],
    ["backend/**", "backend", false],
    ["backend/**", "backendx/a", false],
    ["**/*.md", "README.md", true],
    ["**/*.md", "docs/contributing/README.md", true],
    ["**/*.md", "README.mdx", false],
    ["tsconfig*.json", "tsconfig.json", true],
    ["tsconfig*.json", "frontend/tsconfig.json", false],
    ["backend/Cargo.{toml,lock}", "backend/Cargo.lock", true],
    ["backend/Cargo.{toml,lock}", "backend/Cargo.txt", false],
    ["scripts/ci-changes{,.test}.mjs", "scripts/ci-changes.mjs", true],
    ["scripts/ci-changes{,.test}.mjs", "scripts/ci-changes.test.mjs", true],
    ["scripts/ci-changes{,.test}.mjs", "scripts/ci-changesXmjs", false],
  ])("%s on %s is %s", (pattern, file, expected) => {
    expect(globToRegExp(pattern).test(file)).toBe(expected)
  })
})

describe("groupsFor", () => {
  it.each([
    ["backend/src/commands/generate.rs", ["rust", "ipc"]],
    ["backend/Cargo.lock", ["rust", "ipc"]],
    ["backend/build.rs", ["rust"]],
    ["backend/icons/icon.png", ["rust"]],
    ["backend/tauri.conf.json", ["rust", "frontend"]],
    ["rust-toolchain.toml", ["rust"]],
    ["content/blueprints/qwen-image/manifest.json", ["rust", "frontend"]],
    ["content/blueprints/qwen-image/thumbnail.png", ["rust", "frontend"]],
    ["frontend/lib/generated/bindings.ts", ["frontend", "ipc"]],
    ["frontend/components/studio/studio.tsx", ["frontend"]],
    ["frontend/public/brand-mark.svg", ["frontend"]],
    ["scripts/doc-links.mjs", ["frontend"]],
    ["bun.lock", ["frontend"]],
    ["vitest.config.ts", ["frontend"]],
    ["eslint.config.mjs", ["frontend"]],
    [".github/workflows/release.yml", ["frontend"]],
    ["packaging/msix/Package.appxmanifest", ["frontend"]],
    ["README.md", []],
    ["frontend/lib/generated/README.md", []],
    ["docs/contributing/README.md", []],
    // release-manifest.test.mjs reads the real release notes.
    ["docs/release-notes/0.3.0.md", ["frontend"]],
    ["LICENSE", []],
    ["preview1.png", []],
    ["branding/app-icon.svg", []],
    [".github/dependabot.yml", []],
    [".prettierrc", []],
    [".husky/pre-commit", []],
  ])("%s turns on %j", (file, groups) => {
    expect(groupsFor(file)).toEqual(groups)
  })

  it("knows no rule for a new kind of file", () => {
    expect(groupsFor("new-top-level-thing.toml")).toBeNull()
  })
})

describe("classify", () => {
  it("explains what it turns on", () => {
    expect(classify(["frontend/app/page.tsx"]).reason).toBe(
      "1 changed file need frontend"
    )
    expect(classify(["README.md", "docs/a.md"]).reason).toBe(
      "2 changed files, none that a build or test reads"
    )
  })

  it("runs everything for a file no rule knows, and names it", () => {
    const decision = classify(["README.md", "new-top-level-thing.toml"])
    expect(decision).toMatchObject(EVERYTHING)
    expect(decision.reason).toContain("new-top-level-thing.toml")
  })
})

describe("decide on a pull request", () => {
  it("runs neither half for a docs-only change", () => {
    expect(
      pr(["README.md", "docs/contributing/README.md", "docs/adr/x.md"])
    ).toEqual(NOTHING)
  })

  it("runs only the frontend for a frontend-only change", () => {
    expect(
      pr(["frontend/components/gallery/grid.tsx", "frontend/lib/x.test.ts"])
    ).toEqual({ rust: false, frontend: true, ipc: false })
  })

  it("runs only Rust (with ipc:check) for a Rust-only change", () => {
    expect(pr(["backend/src/recipe/mod.rs", "backend/Cargo.toml"])).toEqual({
      rust: true,
      frontend: false,
      ipc: true,
    })
  })

  it("runs Rust without ipc:check when the bindings can't have moved", () => {
    expect(pr(["backend/build.rs", "rust-toolchain.toml"])).toEqual({
      rust: true,
      frontend: false,
      ipc: false,
    })
  })

  it("runs ipc:check when only the generated bindings change", () => {
    expect(pr(["frontend/lib/generated/bindings.ts"])).toEqual({
      rust: false,
      frontend: true,
      ipc: true,
    })
  })

  it("runs both for content the Rust and Vitest tests read", () => {
    expect(pr(["content/loras/manifest.json"])).toEqual({
      rust: true,
      frontend: true,
      ipc: false,
    })
  })

  it.each([
    [".github/workflows/ci.yml"],
    ["scripts/ci-changes.mjs"],
    ["scripts/ci-changes.test.mjs"],
    [".gitattributes"],
  ])("runs everything when %s changes", (file) => {
    expect(pr(["README.md", file])).toEqual(EVERYTHING)
  })

  it("runs everything when the base is missing or all zeros (a new branch)", () => {
    for (const base of ["", "0000000000000000000000000000000000000000"]) {
      expect(
        decide({
          event: "pull_request",
          ref: "refs/pull/1/merge",
          base,
          git: fakeGit(["README.md"]),
        })
      ).toMatchObject({
        ...EVERYTHING,
        reason: "no base commit to compare with",
      })
    }
  })

  it("runs everything when the base isn't in HEAD's history (a force-push)", () => {
    expect(
      pr(["README.md"], fakeGit(["README.md"], { isAncestor: false }))
    ).toEqual(EVERYTHING)
    expect(
      pr(["README.md"], fakeGit(["README.md"], { hasCommit: false }))
    ).toEqual(EVERYTHING)
  })
})

describe("packageJsonGroups", () => {
  const before = packageJson()

  it("runs only the frontend for a dependency bump", () => {
    const after = packageJson({
      dependencies: { next: "16.3.0", react: "19.2.4" },
    })
    expect(packageJsonGroups(before, after)).toEqual(["frontend"])
    expect(
      packageJsonGroups(before, withDevDependencies({ vitest: "^5.0.0" }))
    ).toEqual(["frontend"])
  })

  it("runs everything when the scripts change", () => {
    const after = packageJson({ scripts: { test: "vitest run --bail 1" } })
    expect(packageJsonGroups(before, after)).toEqual(EVERYTHING_GROUPS)
  })

  it.each([
    ["Prettier", { prettier: "^3.9.0" }],
    ["a Prettier plugin", { "prettier-plugin-tailwindcss": "^0.8.0" }],
    ["a new Prettier plugin", { "@acme/prettier-plugin-x": "^1.0.0" }],
  ])("adds ipc:check when %s changes", (_what, bump) => {
    expect(packageJsonGroups(before, withDevDependencies(bump))).toEqual([
      "frontend",
      "ipc",
    ])
  })

  it("adds ipc:check when a Prettier override appears", () => {
    const after = packageJson({ overrides: { prettier: "3.9.0" } })
    expect(packageJsonGroups(before, after)).toEqual(["frontend", "ipc"])
  })

  it("runs everything when either side is missing or not JSON", () => {
    for (const [a, b] of [
      [null, before],
      [before, null],
      ["{ not json", before],
      [before, "null"],
    ]) {
      expect(packageJsonGroups(a, b)).toEqual(EVERYTHING_GROUPS)
    }
  })
})

describe("decide on a pull request that changes package.json", () => {
  /** What a PR changing `files`, with `package.json` going to `after`, runs. */
  const prWith = (files, after) =>
    pr(files, fakeGit(files, { packageJson: { before: packageJson(), after } }))

  it("runs only the frontend for a dependency-only bump", () => {
    expect(
      prWith(
        ["package.json", "bun.lock"],
        withDevDependencies({ vitest: "^5.0.0" })
      )
    ).toEqual({ rust: false, frontend: true, ipc: false })
  })

  it("runs ipc:check (in the Rust job) for a Prettier bump", () => {
    expect(
      prWith(
        ["package.json", "bun.lock"],
        withDevDependencies({ prettier: "^3.9.0" })
      )
    ).toEqual({ rust: false, frontend: true, ipc: true })
  })

  it("runs everything for a scripts edit", () => {
    expect(
      prWith(["package.json"], packageJson({ scripts: { test: "vitest" } }))
    ).toEqual(EVERYTHING)
  })

  it("keeps what the other files turn on", () => {
    const after = packageJson({ version: "0.2.3" })
    expect(prWith(["package.json", "backend/src/lib.rs"], after)).toEqual(
      EVERYTHING
    )
    expect(prWith(["package.json", "backend/build.rs"], after)).toEqual({
      rust: true,
      frontend: true,
      ipc: false,
    })
  })

  it("runs everything when package.json can't be read", () => {
    expect(pr(["package.json"])).toEqual(EVERYTHING)
  })
})

describe("decide on other events", () => {
  const docsOnly = fakeGit(["README.md"])

  it("runs everything on a push to main", () => {
    expect(
      decide({
        event: "push",
        ref: "refs/heads/main",
        base: BASE,
        git: docsOnly,
      })
    ).toEqual({
      ...EVERYTHING,
      reason: "push to main, where releases come from",
    })
  })

  it("runs everything on a run by hand", () => {
    expect(
      decide({
        event: "workflow_dispatch",
        ref: "refs/heads/dev",
        git: docsOnly,
      })
    ).toEqual({ ...EVERYTHING, reason: "run by hand" })
  })

  it("runs everything on any other push or event", () => {
    for (const [event, ref] of [
      ["push", "refs/heads/dev"],
      ["schedule", "refs/heads/dev"],
    ]) {
      expect(decide({ event, ref, base: BASE, git: docsOnly })).toMatchObject(
        EVERYTHING
      )
    }
  })
})

describe("formatDecision", () => {
  it("writes GITHUB_OUTPUT lines", () => {
    expect(
      formatDecision({
        rust: true,
        frontend: false,
        ipc: true,
        reason: "two\nlines",
      })
    ).toBe("rust=true\nfrontend=false\nipc=true\nreason=two lines")
  })
})

describe("the CLI on a real git history", () => {
  const SCRIPT = resolve(import.meta.dirname, "ci-changes.mjs")
  const temps = []

  afterEach(() => {
    for (const dir of temps.splice(0))
      rmSync(dir, { recursive: true, force: true })
  })

  it("diffs from where the branch left its base, and runs everything after a force-push", () => {
    const repo = mkdtempSync(join(tmpdir(), "ogs-ci-changes-"))
    temps.push(repo)
    const env = {
      ...process.env,
      GIT_AUTHOR_NAME: "Test",
      GIT_AUTHOR_EMAIL: "test@example.invalid",
      GIT_COMMITTER_NAME: "Test",
      GIT_COMMITTER_EMAIL: "test@example.invalid",
      GIT_CONFIG_NOSYSTEM: "1",
    }
    const git = (...args) =>
      execFileSync("git", ["-c", "commit.gpgsign=false", ...args], {
        cwd: repo,
        env,
        encoding: "utf8",
      }).trim()
    const commit = (file, message) => {
      mkdirSync(dirname(join(repo, file)), { recursive: true })
      writeFileSync(join(repo, file), message)
      git("add", file)
      git("commit", "-q", "-m", message)
      return git("rev-parse", "HEAD")
    }
    const run = (base) =>
      execFileSync(
        process.execPath,
        [
          SCRIPT,
          "--event",
          "pull_request",
          "--ref",
          "refs/pull/1/merge",
          "--base",
          base,
        ],
        { cwd: repo, env, encoding: "utf8" }
      )

    git("init", "-q", "-b", "dev")
    const base = commit("README.md", "docs: start")
    git("switch", "-q", "-c", "feature")
    commit("docs/guide.md", "docs: a guide")
    expect(run(base)).toBe(
      "rust=false\nfrontend=false\nipc=false\nreason=1 changed file, none that a build or test reads\n"
    )

    // The base moving on (a Rust change on dev) doesn't count against the branch.
    git("switch", "-q", "dev")
    const movedBase = commit("backend/src/lib.rs", "feat: rust on dev")
    git("switch", "-q", "feature")
    commit("frontend/app/page.tsx", "feat: a page")
    git("merge", "-q", "--no-edit", movedBase)
    expect(run(movedBase)).toContain("rust=false\nfrontend=true\nipc=false")

    // Moving a file into the docs still counts as a change where it was.
    const beforeMove = git("rev-parse", "HEAD")
    git("mv", "frontend/app/page.tsx", "docs/page.md")
    git("commit", "-q", "-m", "docs: move")
    expect(run(beforeMove)).toContain("rust=false\nfrontend=true\nipc=false")

    // A base that HEAD doesn't contain (rewritten history) runs everything.
    git("switch", "-q", "dev")
    const orphan = commit("README.md", "docs: elsewhere")
    git("switch", "-q", "feature")
    expect(run(orphan)).toContain("rust=true\nfrontend=true\nipc=true")
    // About 25 git and node processes: slow on Windows runners.
  }, 60_000)

  it("compares package.json where the branch left its base with HEAD's", () => {
    const repo = mkdtempSync(join(tmpdir(), "ogs-ci-changes-"))
    temps.push(repo)
    const env = {
      ...process.env,
      GIT_AUTHOR_NAME: "Test",
      GIT_AUTHOR_EMAIL: "test@example.invalid",
      GIT_COMMITTER_NAME: "Test",
      GIT_COMMITTER_EMAIL: "test@example.invalid",
      GIT_CONFIG_NOSYSTEM: "1",
    }
    const git = (...args) =>
      execFileSync("git", ["-c", "commit.gpgsign=false", ...args], {
        cwd: repo,
        env,
        encoding: "utf8",
      }).trim()
    const commit = (text, message) => {
      writeFileSync(join(repo, "package.json"), text)
      git("add", "package.json")
      git("commit", "-q", "-m", message)
      return git("rev-parse", "HEAD")
    }
    const run = (base) =>
      execFileSync(
        process.execPath,
        [SCRIPT, "--event", "pull_request", "--base", base],
        { cwd: repo, env, encoding: "utf8" }
      )

    git("init", "-q", "-b", "dev")
    const base = commit(packageJson(), "chore: start")
    git("switch", "-q", "-c", "deps")
    commit(withDevDependencies({ vitest: "^5.0.0" }), "chore(deps): bump")
    expect(run(base)).toContain("rust=false\nfrontend=true\nipc=false")
    commit(packageJson({ scripts: { test: "vitest" } }), "chore: a script")
    expect(run(base)).toContain("rust=true\nfrontend=true\nipc=true")
    // About 15 git and node processes: slow on Windows runners.
  }, 60_000)

  it("prints its usage without an event", () => {
    expect(() =>
      execFileSync(process.execPath, [SCRIPT], { stdio: "pipe" })
    ).toThrow()
  })
})
