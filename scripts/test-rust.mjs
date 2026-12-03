/**
 * Run every Rust test in the backend crate (lib unit tests, bin tests, doctests)
 * on every OS, and exit non-zero when cargo fails.
 *
 * Extra args are forwarded to `cargo test`, e.g. `bun run test:rust -- recipe::`.
 */
import { spawnSync } from "node:child_process"

const result = spawnSync(
  "cargo",
  ["test", "--manifest-path", "backend/Cargo.toml", ...process.argv.slice(2)],
  { stdio: "inherit" }
)

if (result.error) {
  console.error(`[test:rust] Could not run cargo: ${result.error.message}`)
  process.exit(1)
}

process.exit(result.status ?? 1)
