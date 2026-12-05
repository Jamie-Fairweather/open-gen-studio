import { describe, expect, it } from "vitest"
import {
  NO_USER_CHANGES,
  noteLine,
  notesFromCommits,
  releaseNotes,
} from "./release-notes.mjs"

/** Commits from subjects, newest first as git log lists them. */
const commits = (...subjects) =>
  subjects.map((subject) => ({ subject, body: "" }))

describe("notesFromCommits", () => {
  it("groups features and fixes in plain words, oldest first", () => {
    const notes = notesFromCommits(
      commits(
        "chore(release): 0.3.0-rc.1",
        "fix(studio): keep the aspect ratio when switching Blueprint (#316)",
        "docs: explain releases",
        "perf(gallery): load thumbnails faster",
        "feat(gallery): full-screen gallery from the pane title (#297)",
        "Merge branch 'dev' into rc",
        "feat: image export"
      )
    )
    expect(notes).toBe(
      [
        "## Features",
        "",
        "- Image export",
        "- Full-screen gallery from the pane title",
        "",
        "## Fixes",
        "",
        "- Load thumbnails faster",
        "- Keep the aspect ratio when switching Blueprint",
      ].join("\n")
    )
  })

  it("puts breaking changes first, whatever their type", () => {
    const notes = notesFromCommits([
      { subject: "feat: new thing", body: "" },
      {
        subject: "refactor(settings): new settings file",
        body: "BREAKING CHANGE: old settings are reset",
      },
    ])
    expect(notes.startsWith("## Breaking changes\n\n- New settings file")).toBe(
      true
    )
    expect(notes).toContain("## Features\n\n- New thing")
  })

  it("lists a change once even when it landed twice", () => {
    expect(
      notesFromCommits(commits("fix: a crash (#12)", "fix(x): a crash"))
    ).toBe("## Fixes\n\n- A crash")
  })

  it("says so when nothing is user-facing", () => {
    expect(notesFromCommits(commits("chore: tidy", "ci: faster", "Typo"))).toBe(
      NO_USER_CHANGES
    )
    expect(notesFromCommits([])).toBe(NO_USER_CHANGES)
  })

  it("starts each line with a capital and drops the PR number", () => {
    expect(noteLine("add export (#311)")).toBe("Add export")
    expect(noteLine("Already capital")).toBe("Already capital")
  })
})

describe("releaseNotes", () => {
  const written = "# 0.3.0\n\n**Released:** 2026-12-20\n\n## Added\n\n- Export."
  const log = commits("feat: export")

  it("a release uses its written notes when there are any", () => {
    expect(
      releaseNotes({ version: "0.3.0", writtenNotes: written, commits: log })
    ).toBe("## Added\n\n- Export.")
  })

  it("a release without written notes uses the commits", () => {
    expect(
      releaseNotes({ version: "0.3.0", writtenNotes: null, commits: log })
    ).toBe("## Features\n\n- Export")
    expect(
      releaseNotes({
        version: "0.3.0",
        writtenNotes: "# 0.3.0\n",
        commits: log,
      })
    ).toBe("## Features\n\n- Export")
  })

  it("a release candidate always uses the commits", () => {
    expect(
      releaseNotes({
        version: "0.3.0-rc.1",
        writtenNotes: written,
        commits: log,
      })
    ).toBe("## Features\n\n- Export")
  })
})
