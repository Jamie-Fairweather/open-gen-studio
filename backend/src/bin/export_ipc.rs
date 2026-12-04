//! Regenerate `frontend/lib/generated/bindings.ts` - run via `bun run ipc:types`,
//! which then formats the output with Prettier so `bun run ipc:check` sees no diff.

fn main() {
    if let Err(e) = app_lib::ipc::export_typescript_bindings() {
        eprintln!("export failed: {e}");
        std::process::exit(1);
    }
    println!("Wrote frontend/lib/generated/bindings.ts (+ generated consts)");
}
