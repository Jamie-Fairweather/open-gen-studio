/**
 * The release workflows parse and keep the shape docs/contributing/release-version.md
 * describes: branch triggers (no tag trigger), one run per branch at a time, write access
 * only on the jobs that push, build and publish only (the checks ran on the PRs into dev),
 * the warm release cache from rust-cache.yml, and RC vs release differences. actionlint
 * isn't a dependency, so this is the check that runs everywhere.
 */
import { readFileSync } from "node:fs"
import { join, resolve } from "node:path"
import { describe, expect, it } from "vitest"
import { parse } from "yaml"

const REPO_ROOT = resolve(import.meta.dirname, "..")

/** A workflow file, parsed (throws on invalid YAML). */
function workflow(name) {
  return parse(
    readFileSync(join(REPO_ROOT, ".github", "workflows", name), "utf8")
  )
}

/** Every `run:` script of a job, joined. */
function scripts(job) {
  return job.steps
    .map((s) => s.run ?? "")
    .filter(Boolean)
    .join("\n")
}

/** The step with this name. */
function step(job, name) {
  const found = job.steps.find((s) => s.name === name)
  if (!found) throw new Error(`no step "${name}"`)
  return found
}

/** The `uses:` step whose action is exactly `action` (before the `@`). */
function uses(job, action) {
  const found = job.steps.find((s) => s.uses?.split("@")[0] === action)
  if (!found) throw new Error(`no ${action} step`)
  return found
}

/**
 * The variables rust-cache folds into its cache key: every CARGO* and RUST* one in
 * the job's `env:`.
 */
function cacheKeyEnv(job) {
  return Object.fromEntries(
    Object.entries(job.env ?? {}).filter(([name]) => /^(CARGO|RUST)/.test(name))
  )
}

const warmRelease = workflow("rust-cache.yml").jobs["warm-release"]

describe.each([
  ["release-rc.yml", "rc"],
  ["release.yml", "main"],
])("%s", (file, branch) => {
  const wf = workflow(file)

  it("runs on pushes to its branch and by hand, never on tags", () => {
    expect(wf.on.push).toEqual({ branches: [branch] })
    expect(wf.on.push.tags).toBeUndefined()
    expect(wf.on.workflow_dispatch.inputs.version.required).toBe(false)
  })

  it("runs one release per branch at a time, never cancelling one", () => {
    expect(wf.concurrency).toEqual({
      group: "release-${{ github.ref }}",
      "cancel-in-progress": false,
    })
  })

  it("only gives write access to the jobs that push", () => {
    expect(wf.permissions).toEqual({ contents: "read" })
    expect(wf.jobs.plan.permissions).toBeUndefined()
    expect(wf.jobs.release.permissions).toEqual({ contents: "write" })
  })

  it("refuses to run on another branch, and plans with full history and tags", () => {
    const plan = wf.jobs.plan
    expect(plan.steps[0].if).toBe(`github.ref != 'refs/heads/${branch}'`)
    const checkout = plan.steps.find((s) =>
      s.uses?.startsWith("actions/checkout")
    )
    expect(checkout.with["fetch-depth"]).toBe(0)
    expect(scripts(plan)).toContain(
      `bun scripts/next-version.mjs --channel ${branch === "rc" ? "rc" : "stable"} --override "$OVERRIDE"`
    )
  })

  it("skips cleanly when there is nothing to release", () => {
    expect(wf.jobs.release.needs).toBe("plan")
    expect(wf.jobs.release.if).toBe("needs.plan.outputs.action != 'skip'")
  })

  it("commits and tags the version as the bot, checks the version, builds, then pushes and publishes", () => {
    const release = wf.jobs.release
    const names = release.steps.map((s) => s.name).filter(Boolean)
    const order = [
      "Write the version, commit and tag",
      "Check the tag and version",
      "App version check",
      names.find((n) => n.startsWith("Build the")),
      names.find((n) => n.startsWith("Release notes")),
      "Assemble the release assets",
      "Push the release commit and tag",
      names.find((n) => n.startsWith("Publish the")),
    ]
    expect(order.map((n) => names.indexOf(n))).toEqual(
      [...order.map((n) => names.indexOf(n))].sort((a, b) => a - b)
    )
    expect(order.every((n) => names.includes(n))).toBe(true)

    const bump = step(release, "Write the version, commit and tag")
    expect(bump.if).toBe("env.ACTION == 'release'")
    expect(bump.env.HUSKY).toBe("0")
    expect(bump.run).toContain('bun run release:version "$VERSION"')
    expect(bump.run).toContain(
      'git commit --all --message "chore(release): $VERSION"'
    )
    expect(bump.run).toContain("github-actions[bot]")
    expect(step(release, "Check the tag and version").run).toBe(
      'bun scripts/release-manifest.mjs --check "v$VERSION"'
    )
    expect(step(release, "App version check").run).toBe("bun run release:check")
    const push = step(release, "Push the release commit and tag")
    expect(push.if).toBe("env.ACTION == 'release'")
    expect(push.run).toBe(
      `git push --atomic origin "HEAD:refs/heads/${branch}" "refs/tags/v$VERSION"`
    )
  })

  it("only builds and publishes: no checks, lints or tests", () => {
    // They ran on every PR into dev, where everything on rc and main comes from.
    const run = scripts(wf.jobs.release)
    for (const check of [
      "bun run check",
      "bun run test",
      "test:rust",
      "test:coverage",
      "typecheck",
      "lint",
      "vitest",
      "cargo test",
      "cargo clippy",
      "cargo fmt",
      "prettier",
    ]) {
      expect(run, check).not.toContain(check)
    }
  })

  it("restores the release build cache that rust-cache.yml saves on dev, and never saves one", () => {
    const release = wf.jobs.release
    // rust-cache puts every CARGO*/RUST* variable into the key.
    expect(cacheKeyEnv(release)).toEqual(cacheKeyEnv(warmRelease))
    expect(Object.keys(cacheKeyEnv(release))).not.toHaveLength(0)
    expect(release["runs-on"]).toBe(warmRelease["runs-on"])
    const ours = uses(release, "Swatinem/rust-cache")
    const theirs = uses(warmRelease, "Swatinem/rust-cache")
    expect(ours.uses).toBe(theirs.uses)
    expect(ours.with.workspaces).toBe(theirs.with.workspaces)
    expect(ours.with["shared-key"]).toBe("release-windows")
    expect(theirs.with["shared-key"]).toBe("release-windows")
    expect(ours.with["save-if"]).toBe(false)
    const toolchain = (job) => uses(job, "dtolnay/rust-toolchain")
    expect(toolchain(release).uses).toBe(toolchain(warmRelease).uses)
    expect(toolchain(release).with).toEqual(toolchain(warmRelease).with)
    const bun = (job) => uses(job, "oven-sh/setup-bun")
    expect(bun(release)).toEqual(bun(warmRelease))
  })

  it("restores the dev Bun cache, without saving one", () => {
    const release = wf.jobs.release
    const restore = uses(release, "actions/cache/restore")
    const saved = uses(warmRelease, "actions/cache")
    expect(restore.uses.split("@")[1]).toBe(saved.uses.split("@")[1])
    expect(restore.with).toEqual(saved.with)
    expect(
      release.steps.some((s) => s.uses?.startsWith("actions/cache@"))
    ).toBe(false)
    const install = step(release, "Install dependencies")
    expect(install.env).toEqual(step(warmRelease, "Install dependencies").env)
    expect(install.env.BUN_INSTALL_CACHE_DIR).toBe(restore.with.path)
  })
})

describe("rust-cache.yml warm-release", () => {
  it("compiles what the RC workflow's build compiles, unless the cache matched", () => {
    const rcBuild = step(
      workflow("release-rc.yml").jobs.release,
      "Build the installer (no updater files)"
    ).run
    const build = step(warmRelease, "Release build")
    // The same `tauri build`, minus the installer the cache doesn't need.
    expect(build.run).toBe(`${rcBuild} --no-bundle`)
    expect(build.if).toBe("steps.cache.outputs.cache-hit != 'true'")
    expect(uses(warmRelease, "Swatinem/rust-cache").id).toBe("cache")
    // Saving is what makes this the writer: the default (always save).
    expect(uses(warmRelease, "Swatinem/rust-cache").with["save-if"]).toBe(
      undefined
    )
  })

  it("refreshes the Bun cache on every run, so the weekly run keeps it", () => {
    for (const name of ["Cache Bun packages", "Install dependencies"]) {
      expect(step(warmRelease, name).if, name).toBeUndefined()
    }
  })
})

describe("release-rc.yml", () => {
  const release = workflow("release-rc.yml").jobs.release

  it("builds without updater files and publishes an install-only pre-release", () => {
    const run = scripts(release)
    expect(run).toContain("bun run desktop:build:unsigned")
    expect(run).not.toContain("TAURI_SIGNING_PRIVATE_KEY")
    expect(run).toContain("--no-updater")
    const publish = step(release, "Publish the pre-release").run
    expect(publish).toContain("--prerelease")
    expect(publish).not.toContain("latest.json")
    expect(publish).not.toContain("--draft")
  })
})

describe("release.yml", () => {
  const wf = workflow("release.yml")

  it("checks the signing secrets before anything else", () => {
    const first = wf.jobs.plan.steps.slice(0, 2).map((s) => s.name)
    expect(first).toEqual(["Only on main", "Check the signing secrets"])
  })

  it("builds signed and publishes the Latest release with latest.json", () => {
    const release = wf.jobs.release
    const build = step(release, "Build the signed installer")
    expect(build.run).toBe("bun run desktop:build")
    expect(Object.keys(build.env)).toEqual([
      "TAURI_SIGNING_PRIVATE_KEY",
      "TAURI_SIGNING_PRIVATE_KEY_PASSWORD",
    ])
    expect(scripts(release)).not.toContain("--no-updater")
    const publish = step(release, "Publish the release").run
    expect(publish).toContain("release-assets/latest.json")
    expect(publish).toContain("release-assets/*-setup.exe.sig")
    expect(publish).toContain("--latest")
    expect(publish).not.toContain("--draft")
    expect(publish).not.toContain("--prerelease")
  })

  it("then merges main back into dev, opening a PR on conflict", () => {
    const job = wf.jobs["back-merge"]
    expect(job.needs).toEqual(["plan", "release"])
    expect(job.permissions).toEqual({
      contents: "write",
      "pull-requests": "write",
    })
    const run = scripts(job)
    expect(run).toContain(
      'message="chore(release): back-merge v$VERSION into dev"'
    )
    expect(run).toContain('git merge --no-ff -m "$message" origin/main')
    expect(run).toContain("gh pr create --base dev --head main")
    expect(run).toContain("::warning")
  })
})
