/**
 * The CI workflow keeps the shape docs/contributing/README.md#quality-gates describes:
 * PRs into dev and runs by hand; a `changes` job (scripts/ci-changes.mjs) that turns
 * the Rust and frontend jobs on; checks that run every time; Vitest split into shards
 * on Windows; and one `CI result` gate that is green when jobs pass or are skipped and
 * red when one fails. The Rust cache that ci.yml restores is saved on dev by
 * rust-cache.yml, so the two must build the same cache key.
 */
import { spawnSync } from "node:child_process"
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { describe, expect, it } from "vitest"
import { parse } from "yaml"

const REPO_ROOT = resolve(import.meta.dirname, "..")

/** A workflow under .github/workflows, parsed. */
function workflow(file) {
  return parse(
    readFileSync(join(REPO_ROOT, ".github", "workflows", file), "utf8")
  )
}

const wf = workflow("ci.yml")
const cacheWf = workflow("rust-cache.yml")

/** The `uses:` step whose action starts with `action@`. */
function uses(job, action) {
  const found = job.steps.find((s) => s.uses?.startsWith(`${action}@`))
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
  it("runs on PRs into dev and by hand, never on rc or main", () => {
    // Everything reaches dev through a PR; rc and main only build and publish.
    expect(Object.keys(wf.on).sort()).toEqual([
      "pull_request",
      "workflow_dispatch",
    ])
    expect(wf.on.pull_request).toEqual({ branches: ["dev"] })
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
      'bun scripts/ci-changes.mjs --event "$EVENT" --base "$BASE"'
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
    expect(always["runs-on"]).toBe("ubuntu-latest")
    // A fresh install on Linux takes ~2s; a cache entry is ~190 MB.
    expect(always.steps.some((s) => s.uses?.startsWith("actions/cache@"))).toBe(
      false
    )
    const run = scripts(always)
    expect(run).toContain("prettier --check .")
    expect(run).toContain("bun run release:check")
    expect(run).toContain("scripts/doc-links scripts/doc-blueprints")
  })

  it("runs typecheck and ESLint on Linux when frontend files change", () => {
    const frontend = wf.jobs.frontend
    expect(frontend.needs).toBe("changes")
    expect(frontend.if).toBe("needs.changes.outputs.frontend == 'true'")
    // Same result on any OS, and Linux sets up faster.
    expect(frontend["runs-on"]).toBe("ubuntu-latest")
    expect(
      frontend.steps.some((s) => s.uses?.startsWith("actions/cache@"))
    ).toBe(false)
    const run = scripts(frontend)
    expect(run).toContain("bun run typecheck")
    expect(run).toContain("bun run lint:frontend")
    expect(run).not.toContain("bun run test")
  })

  describe("the Vitest job", () => {
    const vitest = wf.jobs.vitest

    it("runs on Windows when frontend files change, with the Bun cache", () => {
      expect(vitest.needs).toBe("changes")
      expect(vitest.if).toBe("needs.changes.outputs.frontend == 'true'")
      expect(vitest["runs-on"]).toBe("windows-latest")
      const cache = step(vitest, "Cache Bun packages")
      expect(cache.if).toBeUndefined()
      expect(cache.with.path).toBe("${{ runner.temp }}/bun-cache")
      expect(step(vitest, "Install dependencies").env).toEqual({
        BUN_INSTALL_CACHE_DIR: "${{ runner.temp }}/bun-cache",
      })
    })

    it("splits every test file across shards 1 to N, which all finish", () => {
      const shards = vitest.strategy.matrix.shard
      expect(shards.length).toBeGreaterThanOrEqual(2)
      // Exactly 1..N, so the shards together run each test file once: a gap or a
      // repeat would skip or double a slice of the suite.
      expect(shards).toEqual(
        Array.from({ length: shards.length }, (_, i) => i + 1)
      )
      expect(Object.keys(vitest.strategy.matrix)).toEqual(["shard"])
      // N comes from the list, so it can't drift from it.
      expect(step(vitest, "Vitest").run).toBe(
        "bun run test --shard=${{ matrix.shard }}/${{ strategy.job-total }}"
      )
      expect(vitest.strategy["fail-fast"]).toBe(false)
      expect(vitest.name).toBe(
        "Vitest (Windows, ${{ matrix.shard }}/${{ strategy.job-total }})"
      )
    })
  })

  it("runs the Rust checks when Rust files change, and the IPC check when the bindings can move", () => {
    const rust = wf.jobs.rust
    expect(rust.needs).toBe("changes")
    expect(rust.if).toBe(
      "needs.changes.outputs.rust == 'true' || needs.changes.outputs.ipc == 'true'"
    )
    expect(rust["runs-on"]).toBe("windows-latest")
    const RUST = "needs.changes.outputs.rust == 'true'"
    const IPC = "needs.changes.outputs.ipc == 'true'"
    // Fastest first, so a failure shows early; the IPC check before the long test run.
    expect(rust.steps.filter((s) => s.if).map((s) => [s.name, s.if])).toEqual([
      ["cargo fmt", RUST],
      ["Clippy", RUST],
      ["Build Rust tests", RUST],
      ["Write IPC bindings", IPC],
      ["Cache Bun packages", IPC],
      ["Install dependencies", IPC],
      ["IPC bindings are up to date", IPC],
      ["Rust tests", RUST],
    ])
    expect(step(rust, "Clippy").run).toBe("bun run lint:rust")
    expect(step(rust, "Rust tests").run).toBe("bun run test:rust")
    // The bindings come from the export test (OGS_IPC_EXPORT_DIR), then get the same
    // Prettier pass and diff as `bun run ipc:check`.
    const write = step(rust, "Write IPC bindings")
    expect(write.env.OGS_IPC_EXPORT_DIR).toBe("${{ runner.temp }}/ipc")
    expect(write.run).toContain(
      "--lib ipc::export_tests::export_ipc_types_to_temp_dir"
    )
    const check = step(rust, "IPC bindings are up to date").run
    expect(check).toContain('cp "$RUNNER_TEMP/ipc/bindings.ts"')
    expect(check).toContain("prettier --write frontend/lib/generated/")
    expect(check).toContain("git diff --exit-code -- frontend/lib/generated/")
  })

  it("restores the dev Rust cache by a fixed key and never saves it from a PR", () => {
    const cache = uses(wf.jobs.rust, "Swatinem/rust-cache")
    expect(cache.with["shared-key"]).toBe("ci-windows")
    expect(cache.with["save-if"]).toBe("${{ github.ref == 'refs/heads/dev' }}")
  })

  it("has tight timeouts, so a hung job stops early", () => {
    expect(
      Object.fromEntries(
        Object.entries(wf.jobs).map(([id, job]) => [id, job["timeout-minutes"]])
      )
    ).toEqual({
      changes: 5,
      always: 10,
      frontend: 15,
      vitest: 20,
      rust: 45,
      result: 5,
    })
  })

  it("keeps the Rust toolchain in step with rust-toolchain.toml", () => {
    const channel = readFileSync(
      join(REPO_ROOT, "rust-toolchain.toml"),
      "utf8"
    ).match(/channel = "([^"]+)"/)[1]
    for (const job of [
      wf.jobs.rust,
      cacheWf.jobs.warm,
      cacheWf.jobs["warm-release"],
    ]) {
      expect(uses(job, "dtolnay/rust-toolchain").with.toolchain).toBe(channel)
    }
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

describe("rust-cache.yml", () => {
  const warm = cacheWf.jobs.warm
  const rust = wf.jobs.rust

  it("runs when the dependency build can change, weekly, and by hand", () => {
    expect(cacheWf.on.push.branches).toEqual(["dev"])
    expect(cacheWf.on.push.paths).toEqual(
      expect.arrayContaining([
        "backend/Cargo.lock",
        "backend/Cargo.toml",
        "rust-toolchain.toml",
        "bun.lock",
        ".github/workflows/rust-cache.yml",
        ".github/workflows/ci.yml",
        ".github/workflows/release-rc.yml",
        ".github/workflows/release.yml",
      ])
    )
    expect(cacheWf.on.schedule).toHaveLength(1)
    expect(cacheWf.on).toHaveProperty("workflow_dispatch")
    expect(cacheWf.permissions).toEqual({ contents: "read" })
  })

  it("builds the same cache key as the Rust job in ci.yml", () => {
    // rust-cache puts every CARGO*/RUST* variable into the key.
    expect(cacheKeyEnv(warm)).toEqual(cacheKeyEnv(rust))
    expect(warm["runs-on"]).toBe(rust["runs-on"])
    const ours = uses(warm, "Swatinem/rust-cache")
    const theirs = uses(rust, "Swatinem/rust-cache")
    expect(ours.uses).toBe(theirs.uses)
    expect(ours.with.workspaces).toBe(theirs.with.workspaces)
    expect(ours.with["shared-key"]).toBe(theirs.with["shared-key"])
    // The default (always save) is what makes this the dev cache's writer.
    expect(ours.with["save-if"]).toBeUndefined()
    const toolchain = (job) => uses(job, "dtolnay/rust-toolchain")
    expect(toolchain(warm).uses).toBe(toolchain(rust).uses)
    expect(toolchain(warm).with).toEqual(toolchain(rust).with)
  })

  it("builds clippy's checks and the test programs, unless the cache matched", () => {
    const run = scripts(warm)
    expect(run).toContain(
      "cargo clippy --manifest-path backend/Cargo.toml --all-targets"
    )
    expect(run).toContain(
      "cargo test --manifest-path backend/Cargo.toml --no-run"
    )
    for (const s of warm.steps.filter((s) => s.run)) {
      expect(s.if, s.name).toBe("steps.cache.outputs.cache-hit != 'true'")
    }
    expect(uses(warm, "Swatinem/rust-cache").id).toBe("cache")
  })
})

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

  it("waits for every other job, every Vitest shard included, and always runs", () => {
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
