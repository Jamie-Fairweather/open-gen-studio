/**
 * The CI workflow keeps the shape docs/contributing/README.md#quality-gates describes:
 * PRs, pushes to main and runs by hand; a `changes` job (scripts/ci-changes.mjs) that
 * turns the Rust and frontend jobs on; checks that run every time; and one `CI result`
 * gate that is green when jobs pass or are skipped and red when one fails.
 */
import { spawnSync } from "node:child_process"
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { describe, expect, it } from "vitest"
import { parse } from "yaml"

const REPO_ROOT = resolve(import.meta.dirname, "..")
const wf = parse(
  readFileSync(join(REPO_ROOT, ".github", "workflows", "ci.yml"), "utf8")
)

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

describe("ci.yml", () => {
  it("runs on PRs into dev and main, pushes to main only, and by hand", () => {
    expect(wf.on.pull_request).toEqual({ branches: ["dev", "main"] })
    expect(wf.on.push).toEqual({ branches: ["main"] })
    expect(wf.on).toHaveProperty("workflow_dispatch")
  })

  it("cancels superseded PR runs only", () => {
    expect(wf.concurrency).toEqual({
      group: "ci-${{ github.ref }}",
      "cancel-in-progress": "${{ github.event_name == 'pull_request' }}",
    })
  })

  it("decides what to run from the PR base, with full history", () => {
    const changes = wf.jobs.changes
    expect(changes.steps[0].with["fetch-depth"]).toBe(0)
    const decide = step(changes, "Work out which checks to run")
    expect(decide.env.BASE).toBe("${{ github.event.pull_request.base.sha }}")
    expect(decide.run).toContain(
      'bun scripts/ci-changes.mjs --event "$EVENT" --ref "$REF" --base "$BASE"'
    )
    expect(decide.run).toContain('"$GITHUB_OUTPUT"')
    // Without pipefail (the default shell), a pipe would let a failing script pass
    // with empty outputs, which skips both halves.
    expect(decide.run).not.toMatch(/ci-changes\.mjs[^\n]*\|/)
    expect(Object.keys(changes.outputs).sort()).toEqual([
      "frontend",
      "ipc",
      "rust",
    ])
  })

  it("runs Prettier, the version check and the doc tests every time", () => {
    const always = wf.jobs.always
    expect(always.needs).toBeUndefined()
    expect(always.if).toBeUndefined()
    const run = scripts(always)
    expect(run).toContain("prettier --check .")
    expect(run).toContain("bun run release:check")
    expect(run).toContain("scripts/doc-links scripts/doc-blueprints")
  })

  it("runs the frontend checks when frontend files change", () => {
    const frontend = wf.jobs.frontend
    expect(frontend.needs).toBe("changes")
    expect(frontend.if).toBe("needs.changes.outputs.frontend == 'true'")
    expect(frontend["runs-on"]).toBe("windows-latest")
    const run = scripts(frontend)
    for (const check of [
      "bun run typecheck",
      "bun run lint:frontend",
      "bun run test",
    ]) {
      expect(run).toContain(check)
    }
  })

  it("runs the Rust checks when Rust files change, and ipc:check when the bindings can move", () => {
    const rust = wf.jobs.rust
    expect(rust.needs).toBe("changes")
    expect(rust.if).toBe(
      "needs.changes.outputs.rust == 'true' || needs.changes.outputs.ipc == 'true'"
    )
    expect(rust["runs-on"]).toBe("windows-latest")
    expect(rust.env.RUST_CHANGED).toBe("${{ needs.changes.outputs.rust }}")
    expect(rust.env.IPC_CHANGED).toBe("${{ needs.changes.outputs.ipc }}")
    for (const name of ["Clippy", "cargo fmt", "Rust tests"]) {
      expect(step(rust, name).if).toBe("env.RUST_CHANGED == 'true'")
    }
    expect(step(rust, "IPC bindings are up to date").if).toBe(
      "env.IPC_CHANGED == 'true'"
    )
    expect(step(rust, "IPC bindings are up to date").run).toBe(
      "bun run ipc:check"
    )
  })

  it("keeps the Rust toolchain in step with rust-toolchain.toml", () => {
    const channel = readFileSync(
      join(REPO_ROOT, "rust-toolchain.toml"),
      "utf8"
    ).match(/channel = "([^"]+)"/)[1]
    const toolchain = wf.jobs.rust.steps.find((s) =>
      s.uses?.startsWith("dtolnay/rust-toolchain@")
    )
    expect(toolchain.with.toolchain).toBe(channel)
  })

  it("caches Cargo only in the Rust job", () => {
    for (const [id, job] of Object.entries(wf.jobs)) {
      const cached = job.steps.some((s) =>
        s.uses?.startsWith("Swatinem/rust-cache@")
      )
      expect(cached, id).toBe(id === "rust")
    }
  })
})

const bash = spawnSync("bash", ["-c", "exit 0"]).status === 0

describe("the changes step", () => {
  const run = step(wf.jobs.changes, "Work out which checks to run").run

  /**
   * Run the step the way GitHub does (`bash -e`, no pipefail) with `bun` standing in
   * for the script; its exit code and what it wrote to `$GITHUB_OUTPUT`.
   */
  function runStep(fakeBun) {
    const dir = mkdtempSync(join(tmpdir(), "ogs-ci-step-"))
    try {
      const output = join(dir, "output").replaceAll("\\", "/")
      writeFileSync(output, "")
      const { status } = spawnSync(
        "bash",
        ["-e", "-c", `bun() { ${fakeBun}; }\n${run}`],
        {
          env: { ...process.env, GITHUB_OUTPUT: output },
          encoding: "utf8",
        }
      )
      return { status, written: readFileSync(output, "utf8") }
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  }

  it.skipIf(!bash)("writes the script's decision to the outputs", () => {
    expect(
      runStep("printf 'rust=true\\nfrontend=false\\nipc=true\\nreason=x\\n'")
    ).toEqual({
      status: 0,
      written: "rust=true\nfrontend=false\nipc=true\nreason=x\n",
    })
  })

  it.skipIf(!bash)(
    "fails when the script fails, instead of skipping both halves",
    () => {
      expect(runStep("echo boom >&2; return 1").status).not.toBe(0)
    }
  )
})

describe("the CI result gate", () => {
  const gate = wf.jobs.result

  it("waits for every other job and always runs", () => {
    expect(gate.name).toBe("CI result")
    expect(gate.if).toBe("always()")
    expect([...gate.needs].sort()).toEqual(
      Object.keys(wf.jobs)
        .filter((id) => id !== "result")
        .sort()
    )
    expect(gate.steps[0].env.RESULTS).toBe("${{ join(needs.*.result, ' ') }}")
  })

  /** Run the gate's script with these job results; its exit code. */
  function runGate(results) {
    return spawnSync("bash", ["-c", gate.steps[0].run], {
      env: { ...process.env, RESULTS: results },
      encoding: "utf8",
    }).status
  }

  it.skipIf(!bash)("passes when jobs passed or were skipped", () => {
    expect(runGate("success success success success")).toBe(0)
    expect(runGate("success success skipped skipped")).toBe(0)
  })

  it.skipIf(!bash)("fails when a job failed or was cancelled", () => {
    expect(runGate("success success failure skipped")).toBe(1)
    expect(runGate("success cancelled skipped success")).toBe(1)
    expect(runGate("failure success skipped skipped")).toBe(1)
  })
})
