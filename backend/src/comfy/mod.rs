mod install;
mod launch;
mod os_process;
mod paths;
mod pip_guard;
mod process;
mod python_setup;
pub mod supervisor;
mod torch_probe;
mod vc_redist;

#[allow(unused_imports)]
pub use install::{
    comfy_pin_status, configure_portable_core, effective_gpu_choice, external_portable_trees,
    extract_portable_core, install_space_problem, kept_portable_archive, old_install_survived,
    pinned_version, portable_archive_path, portable_install_usable, portable_kind_for_app,
    portable_runs, remove_stale_portable_archives, resolve_portable_download, short_tree_home,
    take_replaced_flag,
};
pub use launch::{ComfyLaunchState, LaunchOptions};
#[allow(unused_imports)]
pub use paths::{
    command_portable_python, find_portable_root, installed_portable_kind, live_portable_root,
    live_portable_root_for_app, models_dir, path_too_long_for_pip, portable_pin_matches,
    portable_python_exe, process_portable_root, read_pin_marker, runtimes_dir,
    stage_requirements_for_pip, unblock_embedded_python, ComfyInstance, ProcessState,
    RuntimeProgress, RuntimeStage, ENGINE,
};
pub use pip_guard::{ensure_pip_constraints, pip_deps_current, run_pip_install, verify_torch_cuda};
pub use python_setup::prepare_portable_python;

/// Progress for UI during install / start (Downloads panel + settings).
pub fn emit_runtime_progress(app: &tauri::AppHandle, stage: RuntimeStage, message: &str) {
    paths::emit_progress(app, stage, message);
}
#[allow(unused_imports)]
pub use process::{
    crash_message, healthy_port, is_process_alive, kill_orphan, kill_portable_python,
    last_log_path, live_port, mark_nodes_changed, start_in_progress, stop, LOG_FILE_NAME,
    PREVIOUS_LOG_FILE_NAME, START_STOPPED,
};
