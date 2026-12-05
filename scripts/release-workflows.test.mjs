/**
 * The release workflows parse and keep the shape docs/contributing/release-version.md
 * describes: branch triggers (no tag trigger), one run per branch at a time, write access
 * only on the jobs that push, and RC vs release differences. actionlint isn't a dependency,
 * so this is the check that runs everywhere.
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

  it("commits and tags the version as the bot, checks, builds, then pushes and publishes", () => {
    const release = wf.jobs.release
    const names = release.steps.map((s) => s.name).filter(Boolean)
    const order = [
      "Write the version, commit and tag",
      "Check the tag and version",
      "Checks",
      "Tests",
      "Rust tests",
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
    expect(step(release, "Checks").run).toBe("bun run check")
    expect(step(release, "Tests").run).toBe("bun run test")
    expect(step(release, "Rust tests").run).toBe("bun run test:rust")
    const push = step(release, "Push the release commit and tag")
    expect(push.if).toBe("env.ACTION == 'release'")
    expect(push.run).toBe(
      `git push --atomic origin "HEAD:refs/heads/${branch}" "refs/tags/v$VERSION"`
    )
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
