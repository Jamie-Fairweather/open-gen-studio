import { execFileSync } from "node:child_process"
import { mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { afterEach, describe, expect, it } from "vitest"
import {
  bumpKind,
  compareVersions,
  formatPlan,
  isReleasable,
  nextBase,
  nextRcNumber,
  parseCommit,
  planRelease,
  releaseTags,
} from "./next-version.mjs"

/** Commits from subjects (and an optional body after a blank line). */
const commits = (...messages) =>
  messages.map((m) => {
    const [subject, ...rest] = m.split("\n\n")
    return { subject, body: rest.join("\n\n") }
  })

/**
 * A fake history: `log` maps each tag (and null for the start) to the commits after it.
 */
function history({ allTags, mergedTags = allTags, headTags = [], log }) {
  return {
    allTags,
    mergedTags,
    headTags,
    commitsSince: (tag) => {
      if (!(String(tag) in log)) throw new Error(`no log for ${tag}`)
      return commits(...log[String(tag)])
    },
  }
}

describe("parseCommit", () => {
  it("reads type, scope, breaking and description", () => {
    expect(parseCommit(commits("feat(studio): add image export")[0])).toEqual({
      type: "feat",
      scope: "studio",
      breaking: false,
      description: "add image export",
    })
    expect(parseCommit(commits("fix!: drop old settings")[0])?.breaking).toBe(
      true
    )
    expect(
      parseCommit(
        commits("refactor: move files\n\nBREAKING CHANGE: paths changed")[0]
      )?.breaking
    ).toBe(true)
    expect(parseCommit(commits("Update README")[0])).toBeNull()
  })

  it("leaves out merges and the bot's release commits", () => {
    expect(isReleasable(commits("chore(release): 0.3.0")[0])).toBe(false)
    expect(isReleasable(commits("Merge branch 'dev' into rc")[0])).toBe(false)
    expect(isReleasable(commits("chore: tidy")[0])).toBe(true)
  })
})

describe("nextBase", () => {
  it("any feat makes the next minor", () => {
    expect(nextBase("0.2.2", commits("fix: a", "feat(x): b", "chore: c"))).toBe(
      "0.3.0"
    )
    expect(nextBase("1.4.2", commits("feat: b"))).toBe("1.5.0")
  })

  it("only fixes and other types make the next patch", () => {
    expect(nextBase("0.2.2", commits("fix: a", "perf: b", "docs: c"))).toBe(
      "0.2.3"
    )
    expect(nextBase("0.2.2", commits("Not conventional"))).toBe("0.2.3")
  })

  it("a breaking change below 1.0 makes the next minor", () => {
    expect(nextBase("0.2.2", commits("fix!: a"))).toBe("0.3.0")
    expect(
      nextBase("0.9.1", commits("refactor: a\n\nBREAKING CHANGE: gone"))
    ).toBe("0.10.0")
  })

  it("a breaking change from 1.0 makes the next major", () => {
    expect(nextBase("1.0.0", commits("feat(api)!: a"))).toBe("2.0.0")
    expect(nextBase("2.3.4", commits("fix: x\n\nBREAKING-CHANGE: y"))).toBe(
      "3.0.0"
    )
  })

  it("nothing releasable moves nothing", () => {
    expect(bumpKind(commits("chore(release): 0.3.0"))).toBeNull()
    expect(nextBase("0.2.2", [])).toBeNull()
  })
})

describe("version order and tags", () => {
  it("orders by SemVer precedence", () => {
    const sorted = ["0.3.0", "0.3.0-rc.10", "0.2.2", "0.3.0-rc.2", "1.0.0"]
      .sort(compareVersions)
      .reverse()
    expect(sorted).toEqual([
      "1.0.0",
      "0.3.0",
      "0.3.0-rc.10",
      "0.3.0-rc.2",
      "0.2.2",
    ])
    expect(compareVersions("1.0.0-alpha", "1.0.0-alpha.1")).toBeLessThan(0)
    expect(compareVersions("1.0.0-1", "1.0.0-alpha")).toBeLessThan(0)
  })

  it("keeps only the workflows' tags, newest first", () => {
    expect(
      releaseTags(["v0.2.2", "nightly", "v0.3.0-rc.1", "v0.3.0-beta.1"]).map(
        (t) => t.tag
      )
    ).toEqual(["v0.3.0-rc.1", "v0.2.2"])
  })

  it("counts RCs per base version", () => {
    const tags = ["v0.3.0-rc.1", "v0.3.0-rc.2", "v0.3.0-rc.10", "v0.4.0-rc.7"]
    expect(nextRcNumber("0.3.0", tags)).toBe(11)
    expect(nextRcNumber("0.4.0", tags)).toBe(8)
    expect(nextRcNumber("0.5.0", tags)).toBe(1)
  })
})

describe("planRelease on rc", () => {
  it("makes the first RC of the next version", () => {
    const plan = planRelease({
      channel: "rc",
      ...history({
        allTags: ["v0.2.1", "v0.2.2"],
        log: { "v0.2.2": ["feat(gallery): full screen", "fix: crash"] },
      }),
    })
    expect(plan).toEqual({
      action: "release",
      version: "0.3.0-rc.1",
      since: "v0.2.2",
    })
  })

  it("counts up from the highest RC of that version, even one not merged here", () => {
    const plan = planRelease({
      channel: "rc",
      ...history({
        allTags: ["v0.2.2", "v0.3.0-rc.1", "v0.3.0-rc.2", "v0.3.0-rc.3"],
        mergedTags: ["v0.2.2", "v0.3.0-rc.1", "v0.3.0-rc.2"],
        log: {
          "v0.3.0-rc.2": ["fix: another"],
          "v0.2.2": ["feat: a", "chore(release): 0.3.0-rc.1", "fix: another"],
        },
      }),
    })
    expect(plan).toEqual({
      action: "release",
      version: "0.3.0-rc.4",
      since: "v0.3.0-rc.2",
    })
  })

  it("moves to a new base when a feat lands after a fix-only RC", () => {
    const plan = planRelease({
      channel: "rc",
      ...history({
        allTags: ["v0.2.2", "v0.2.3-rc.1"],
        log: {
          "v0.2.3-rc.1": ["feat: new"],
          "v0.2.2": ["fix: a", "chore(release): 0.2.3-rc.1", "feat: new"],
        },
      }),
    })
    expect(plan).toMatchObject({ action: "release", version: "0.3.0-rc.1" })
  })

  it("skips when nothing landed since the last RC", () => {
    const plan = planRelease({
      channel: "rc",
      ...history({
        allTags: ["v0.2.2", "v0.3.0-rc.1"],
        log: { "v0.3.0-rc.1": ["Merge branch 'dev' into rc"] },
      }),
    })
    expect(plan).toEqual({
      action: "skip",
      reason: "Nothing to release: no new commits since v0.3.0-rc.1.",
    })
  })

  it("skips after a back-merge brought only the release commit", () => {
    const plan = planRelease({
      channel: "rc",
      ...history({
        allTags: ["v0.2.2", "v0.3.0-rc.1", "v0.3.0"],
        log: { "v0.3.0": [] },
      }),
    })
    expect(plan.action).toBe("skip")
  })

  it("resumes when HEAD is already a tagged RC (a re-run after a failed build)", () => {
    const plan = planRelease({
      channel: "rc",
      ...history({
        allTags: ["v0.2.2", "v0.3.0-rc.1", "v0.3.0-rc.2"],
        headTags: ["v0.3.0-rc.2"],
        log: {},
      }),
    })
    expect(plan).toEqual({
      action: "resume",
      version: "0.3.0-rc.2",
      since: "v0.3.0-rc.1",
    })
  })

  it("uses an override as the base", () => {
    const plan = planRelease({
      channel: "rc",
      override: "1.0.0",
      ...history({
        allTags: ["v0.2.2", "v1.0.0-rc.1"],
        mergedTags: ["v0.2.2"],
        log: { "v0.2.2": ["fix: a"] },
      }),
    })
    expect(plan).toMatchObject({ action: "release", version: "1.0.0-rc.2" })
  })

  it("keeps an overridden base for the next RCs", () => {
    const plan = planRelease({
      channel: "rc",
      ...history({
        allTags: ["v0.2.2", "v1.0.0-rc.1"],
        log: {
          "v1.0.0-rc.1": ["fix: b"],
          "v0.2.2": ["feat: a", "chore(release): 1.0.0-rc.1", "fix: b"],
        },
      }),
    })
    // The commits alone would say 0.3.0; the RC before was overridden to 1.0.0.
    expect(plan).toEqual({
      action: "release",
      version: "1.0.0-rc.2",
      since: "v1.0.0-rc.1",
    })
  })
})

describe("planRelease on main", () => {
  it("releases the base of the RC it merged", () => {
    const plan = planRelease({
      channel: "stable",
      ...history({
        allTags: ["v0.2.2", "v0.3.0-rc.1", "v0.3.0-rc.2"],
        log: {
          "v0.2.2": [
            "fix: a",
            "chore(release): 0.3.0-rc.1",
            "fix: b",
            "chore(release): 0.3.0-rc.2",
          ],
        },
      }),
    })
    // The commits alone would say 0.2.3; the RC said 0.3.0 (e.g. an override).
    expect(plan).toEqual({
      action: "release",
      version: "0.3.0",
      since: "v0.2.2",
    })
  })

  it("works the version out from commits when no RC was cut", () => {
    const plan = planRelease({
      channel: "stable",
      ...history({
        allTags: ["v0.2.2"],
        log: { "v0.2.2": ["fix: hotfix"] },
      }),
    })
    expect(plan).toMatchObject({ action: "release", version: "0.2.3" })
  })

  it("never releases less than the commits say", () => {
    const plan = planRelease({
      channel: "stable",
      ...history({
        allTags: ["v0.2.2", "v0.2.3-rc.1"],
        log: { "v0.2.2": ["fix: a", "chore(release): 0.2.3-rc.1", "feat: b"] },
      }),
    })
    expect(plan).toMatchObject({ action: "release", version: "0.3.0" })
  })

  it("skips when nothing landed since the last release", () => {
    const plan = planRelease({
      channel: "stable",
      ...history({
        allTags: ["v0.2.2", "v0.3.0-rc.1", "v0.3.0"],
        log: { "v0.3.0": ["Merge branch 'rc'"] },
      }),
    })
    expect(plan).toEqual({
      action: "skip",
      reason: "Nothing to release: no new commits since v0.3.0.",
    })
  })

  it("refuses a version that is already tagged", () => {
    expect(() =>
      planRelease({
        channel: "stable",
        ...history({
          allTags: ["v0.2.2", "v0.3.0"],
          mergedTags: ["v0.2.2"],
          log: { "v0.2.2": ["feat: a"] },
        }),
      })
    ).toThrow(/v0\.3\.0 already exists/)
  })

  it("resumes when HEAD is the tagged release commit", () => {
    const plan = planRelease({
      channel: "stable",
      ...history({
        allTags: ["v0.2.2", "v0.3.0-rc.1", "v0.3.0"],
        headTags: ["v0.3.0"],
        log: {},
      }),
    })
    expect(plan).toEqual({
      action: "resume",
      version: "0.3.0",
      since: "v0.2.2",
    })
  })

  it("an RC tag on HEAD doesn't count as the release (rc fast-forwarded into main)", () => {
    const plan = planRelease({
      channel: "stable",
      ...history({
        allTags: ["v0.2.2", "v0.3.0-rc.1"],
        headTags: ["v0.3.0-rc.1"],
        log: { "v0.2.2": ["feat: a", "chore(release): 0.3.0-rc.1"] },
      }),
    })
    expect(plan).toMatchObject({ action: "release", version: "0.3.0" })
  })
})

describe("override", () => {
  const base = history({ allTags: ["v0.2.2"], log: { "v0.2.2": ["fix: a"] } })

  it("replaces the worked-out version", () => {
    expect(
      planRelease({ channel: "stable", override: "1.0.0", ...base })
    ).toMatchObject({ action: "release", version: "1.0.0" })
  })

  it("must be a plain version above the last release", () => {
    expect(() =>
      planRelease({ channel: "rc", override: "0.3.0-rc.1", ...base })
    ).toThrow(/plain X\.Y\.Z/)
    expect(() =>
      planRelease({ channel: "stable", override: "0.2.2", ...base })
    ).toThrow(/above the last release 0\.2\.2/)
    expect(() =>
      planRelease({ channel: "stable", override: "v1.0.0", ...base })
    ).toThrow(/not a SemVer version/)
  })

  it("can't apply to a re-run of a tagged release", () => {
    expect(() =>
      planRelease({
        channel: "stable",
        override: "1.0.0",
        ...history({ allTags: ["v0.3.0"], headTags: ["v0.3.0"], log: {} }),
      })
    ).toThrow(/already the release commit for 0\.3\.0/)
  })
})

describe("formatPlan", () => {
  it("writes GITHUB_OUTPUT lines", () => {
    expect(
      formatPlan({ action: "release", version: "0.3.0-rc.1", since: null })
    ).toBe("action=release\nversion=0.3.0-rc.1\nsince=\nreason=")
    expect(formatPlan({ action: "skip", reason: "Nothing." })).toBe(
      "action=skip\nversion=\nsince=\nreason=Nothing."
    )
  })
})

describe("the CLI on a real git history", () => {
  const SCRIPT = resolve(import.meta.dirname, "next-version.mjs")
  const temps = []

  afterEach(() => {
    for (const dir of temps.splice(0))
      rmSync(dir, { recursive: true, force: true })
  })

  it("reads tags and commits with git", () => {
    const repo = mkdtempSync(join(tmpdir(), "ogs-next-version-"))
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
      })
    let n = 0
    const commit = (message) => {
      writeFileSync(join(repo, "f.txt"), String((n += 1)))
      git("add", "f.txt")
      git("commit", "-q", "-m", message)
    }
    const run = (...args) =>
      execFileSync(process.execPath, [SCRIPT, ...args], {
        cwd: repo,
        env,
        encoding: "utf8",
      })

    git("init", "-q")
    commit("feat: first")
    git("tag", "v0.2.2")
    expect(run("--channel", "rc")).toContain("action=skip")

    commit("fix: a bug")
    commit("feat(studio): a feature\n\nWith a body.")
    expect(run("--channel", "rc")).toBe(
      "action=release\nversion=0.3.0-rc.1\nsince=v0.2.2\nreason=\n"
    )

    commit("chore(release): 0.3.0-rc.1")
    git("tag", "-a", "v0.3.0-rc.1", "-m", "0.3.0-rc.1")
    expect(run("--channel", "rc")).toContain(
      "action=resume\nversion=0.3.0-rc.1"
    )
    expect(run("--channel", "stable")).toContain(
      "action=release\nversion=0.3.0"
    )
    // About 15 git and node processes: 4.4s of the default 5s on a Windows runner.
  }, 30_000)
})
