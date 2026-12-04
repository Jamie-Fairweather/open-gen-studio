//! Desktop binary entry. Hides the extra console window in Windows release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `--remove-app-data` (Settings > Storage, the uninstaller) runs without the app.
    if let Some(code) = app_lib::run_command_line_task() {
        std::process::exit(code);
    }
    app_lib::run();
}
