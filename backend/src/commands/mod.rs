//! Tauri IPC command handlers, split by domain (mirrors `providers/` layout).

mod blueprints;
mod chat;
mod control_models;
mod data_dir;
mod downloads;
mod gallery;
mod generate;
mod jobs;
mod loras;
mod prompt_tools;
mod prompts;
mod raw_body;
mod runtime;
mod segment;
mod settings;
mod state;
mod storage;
mod updater;
mod upscale;
mod util;

pub use state::AppState;
// Used from `lib.rs` setup (outside this module).
pub use runtime::{enqueue_comfy_install, launch_install_action, LaunchInstall};

/// Specta + tauri-specta builder: typed commands and TypeScript export.
///
/// Must live here so `collect_commands!` can see private command modules.
pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        // Match existing `host.ts` / Tauri invoke: errors throw, not Result unions.
        .error_handling(tauri_specta::ErrorHandlingMode::Throw)
        .commands(tauri_specta::collect_commands![
            settings::list_settings,
            settings::set_setting,
            settings::set_provider_token,
            settings::clear_provider_token,
            settings::provider_token_status,
            settings::check_hf_access,
            settings::get_image_check_license,
            data_dir::get_data_dir_info,
            data_dir::get_drive_space,
            data_dir::pick_data_dir,
            data_dir::is_data_dir_moving,
            data_dir::set_data_dir,
            data_dir::open_data_dir,
            data_dir::open_logs_dir,
            data_dir::collect_diagnostics,
            data_dir::relaunch_app,
            data_dir::remove_all_app_data,
            storage::get_storage_report,
            storage::clean_storage,
            jobs::list_jobs,
            jobs::list_job_history,
            jobs::pause_job,
            jobs::resume_job,
            jobs::reorder_job_queue,
            jobs::clear_job_queue,
            jobs::delete_job_history_item,
            jobs::clear_job_history,
            gallery::list_gallery,
            gallery::delete_gallery_items,
            gallery::set_gallery_favorite,
            gallery::list_gallery_blueprints,
            gallery::rescan_gallery_folder,
            gallery::export_gallery_items,
            gallery::save_gallery_item_as,
            gallery::start_gallery_drag,
            gallery::reveal_gallery_item,
            gallery::copy_gallery_image_to_clipboard,
            gallery::find_reuse_images,
            util::detect_gpu,
            util::get_system_specs,
            util::spellcheck_suggestions,
            runtime::list_runtimes,
            runtime::install_comfyui,
            runtime::start_comfyui,
            runtime::stop_comfyui,
            runtime::comfy_launch_options,
            runtime::set_comfy_launch_options,
            runtime::reveal_comfyui_log,
            runtime::comfyui_status,
            runtime::runtime_pins_status,
            runtime::comfyui_update_check,
            blueprints::list_blueprints,
            blueprints::uninstall_blueprint,
            loras::list_loras,
            loras::list_broken_loras,
            loras::get_lora,
            loras::uninstall_lora_variant,
            loras::save_user_lora,
            loras::delete_user_lora,
            loras::open_user_loras_dir,
            loras::set_user_lora_thumbnail,
            loras::clear_user_lora_thumbnail,
            upscale::list_upscalers,
            upscale::usdu_node_ready,
            upscale::upscale_gallery_image,
            segment::select_mask_by_name,
            segment::remove_background,
            control_models::list_control_models,
            control_models::list_custom_nodes,
            blueprints::list_model_files,
            blueprints::open_models_dir,
            blueprints::get_blueprint,
            blueprints::save_user_blueprint,
            blueprints::delete_user_blueprint,
            blueprints::open_user_blueprints_dir,
            blueprints::set_user_blueprint_thumbnail,
            blueprints::clear_user_blueprint_thumbnail,
            util::open_external_url,
            util::show_snap_layouts,
            downloads::resolve_model_url,
            downloads::expand_civitai_lora_url,
            generate::generate_images,
            generate::retry_job,
            generate::cancel_job,
            generate::list_job_queue,
            prompts::list_prompts,
            prompts::save_prompt,
            prompts::unsave_prompt,
            prompts::forget_prompt,
            prompt_tools::list_prompt_tools_models,
            prompt_tools::set_prompt_tools_model,
            prompt_tools::ensure_prompt_tools_provider,
            downloads::ensure_download,
            downloads::uninstall_catalog_row,
            downloads::list_downloads,
            downloads::pause_download,
            downloads::resume_download,
            downloads::cancel_download,
            downloads::clear_download_history,
            prompt_tools::save_temp_tool_image,
            prompt_tools::paste_tool_image,
            prompt_tools::discard_temp_tool_image,
            prompt_tools::run_image_to_prompt,
            prompt_tools::run_prompt_enhance,
            chat::chat_create_thread,
            chat::chat_list_threads,
            chat::chat_get_thread,
            chat::chat_switch_branch,
            chat::chat_delete_thread,
            chat::chat_delete_branch,
            chat::chat_send_message,
            chat::chat_retry,
            chat::chat_edit_message,
            chat::chat_stop,
            chat::chat_get_thinking,
            chat::chat_set_thinking,
            chat::chat_get_last_blueprint,
            chat::chat_set_thread_blueprint,
            chat::chat_edit_blueprint_to_install,
            updater::get_update_channel,
            updater::get_update_blocker,
            updater::check_for_update,
            updater::download_update,
            updater::install_update,
        ])
        // Every host event: emitted with `tauri_specta::Event::emit`, exported as `events`.
        // `ipc::export_tests` fails if an `Event` type is missing here.
        .events(tauri_specta::collect_events![
            crate::ipc::JobProgress,
            crate::ipc::JobQueueSnapshot,
            crate::ipc::JobUpdated,
            crate::ipc::JobHistoryChanged,
            crate::download::DownloadProgress,
            crate::download_manager::DownloadSnapshot,
            crate::ipc::GalleryAdded,
            crate::ipc::GalleryUpdated,
            crate::ipc::GalleryDeleted,
            crate::ipc::CatalogProgress,
            crate::ipc::LorasUpdated,
            crate::ipc::UpscaleUpdated,
            crate::ipc::CustomNodesUpdated,
            crate::ipc::BlueprintsUpdated,
            crate::blueprints::BlueprintSizes,
            crate::blueprints::BlueprintProbe,
            crate::comfy::RuntimeProgress,
            crate::ipc::RuntimeUpdated,
            crate::app_paths::DataDirProgress,
            crate::ipc::DataDirCloseBlocked,
            crate::ipc::ChatThreadUpdated,
            crate::ipc::ChatMessageUpdated,
            crate::updater::UpdateProgress,
        ])
        // Not all of these appear in command signatures (allowlists, stored JSON).
        .typ::<crate::recipe::RecipeArch>()
        .typ::<crate::recipe::ArchDefaults>()
        .typ::<crate::recipe::ArchProfile>()
        .typ::<crate::recipe::SavedDefaultRange>()
        .typ::<crate::prompt_tools::PromptFormat>()
        .typ::<crate::prompt_tools::PromptTarget>()
        .typ::<crate::ipc::JobQueueItem>()
        .typ::<crate::ipc::JobHistoryItem>()
        .typ::<crate::ipc::ComfyStatus>()
        .typ::<crate::ipc::GenerateParams>()
        .typ::<crate::ipc::GalleryMetadata>()
        .typ::<crate::ipc::SelectMaskParams>()
        .typ::<crate::ipc::RemoveBackgroundParams>()
        .typ::<crate::upscale::UpscaleRequest>()
        .typ::<crate::recipe::Img2ImgRequest>()
        .typ::<crate::recipe::ControlNetRequest>()
        .typ::<crate::recipe::ControlType>()
        .typ::<crate::recipe::StyleReferenceRequest>()
        .typ::<crate::recipe::LayoutRequest>()
        // What `chat_messages.parts_json` holds.
        .typ::<crate::chat::turn::parts::ChatPart>()
}

#[cfg(test)]
mod tests {
    /// Commands that may stay plain `fn`, which Tauri runs on the window's main thread. Each one
    /// only touches memory or makes a quick SQLite read/write, and staying on the main thread
    /// keeps rapid calls (setting toggles, favourite stars, queue reorders) in the order they were
    /// sent.
    /// `pick_data_dir` shows a modal folder picker, which belongs on the main thread.
    /// Everything else does disk, network, process or GPU work and must be `async` +
    /// [`super::util::run_blocking`].
    const MAIN_THREAD_COMMANDS: &[&str] = &[
        "clear_job_history",
        "delete_gallery_items",
        "delete_job_history_item",
        "forget_prompt",
        "get_image_check_license",
        "get_update_blocker",
        "get_update_channel",
        "is_data_dir_moving",
        "list_downloads",
        "list_jobs",
        "list_runtimes",
        "list_settings",
        "pause_download",
        "pick_data_dir",
        "relaunch_app",
        "reorder_job_queue",
        "resume_download",
        "save_prompt",
        "set_gallery_favorite",
        "set_setting",
        "unsave_prompt",
    ];

    /// Names of `#[tauri::command]` functions declared without `async` in `src`.
    fn sync_commands(src: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut in_command = false;
        for line in src.lines().map(str::trim) {
            if line.starts_with("#[tauri::command") {
                in_command = true;
            } else if in_command && line.starts_with("pub ") {
                if let Some(rest) = line.strip_prefix("pub fn ") {
                    out.push(rest.split('(').next().unwrap_or("").to_string());
                }
                in_command = false;
            }
        }
        out
    }

    #[test]
    fn slow_commands_never_run_on_the_main_thread() {
        let sources = [
            include_str!("blueprints.rs"),
            include_str!("chat.rs"),
            include_str!("data_dir.rs"),
            include_str!("downloads.rs"),
            include_str!("gallery.rs"),
            include_str!("generate.rs"),
            include_str!("jobs.rs"),
            include_str!("loras.rs"),
            include_str!("prompt_tools.rs"),
            include_str!("prompts.rs"),
            include_str!("runtime.rs"),
            include_str!("settings.rs"),
            include_str!("storage.rs"),
            include_str!("updater.rs"),
            include_str!("upscale.rs"),
            include_str!("util.rs"),
        ];
        let mut sync: Vec<String> = sources.iter().flat_map(|s| sync_commands(s)).collect();
        sync.sort();
        assert_eq!(
            sync, MAIN_THREAD_COMMANDS,
            "a new sync command runs on the window's main thread: make it async and use \
             run_blocking, or add it to MAIN_THREAD_COMMANDS if it is truly instant"
        );
    }

    /// Command names inside the first `collect_commands![ ... ]` in `src`.
    fn registered_commands(src: &str) -> Vec<String> {
        let start = src.find("collect_commands![").expect("command list") + 18;
        let end = start + src[start..].find(']').expect("end of command list");
        let mut names: Vec<String> = src[start..end]
            .split(',')
            .filter_map(|entry| entry.trim().rsplit("::").next())
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect();
        names.sort();
        names
    }

    /// Quoted names inside `commands.allow = [ ... ]` in a permission file.
    fn allowed_commands(toml: &str) -> Vec<String> {
        let start = toml.find("commands.allow = [").expect("allow list") + 18;
        let end = start + toml[start..].find(']').expect("end of allow list");
        let mut names: Vec<String> = toml[start..end]
            .split(',')
            .map(|entry| entry.trim().trim_matches('"').to_string())
            .filter(|name| !name.is_empty())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn host_allowlist_is_exactly_the_registered_commands() {
        let registered = registered_commands(include_str!("mod.rs"));
        let allowed = allowed_commands(include_str!("../../permissions/host.toml"));
        assert!(registered.len() > 50, "the command list was not found");
        let missing: Vec<_> = registered.iter().filter(|c| !allowed.contains(c)).collect();
        let stale: Vec<_> = allowed.iter().filter(|c| !registered.contains(c)).collect();
        assert!(
            missing.is_empty() && stale.is_empty(),
            "permissions/host.toml is out of step with collect_commands!: \
             add {missing:?}, remove {stale:?}"
        );
    }

    /// The command access list compiled into the app, resolved the way `generate_context!` does.
    ///
    /// Reads the files `tauri-build` writes to `OUT_DIR` (the same ones `generate_context!`
    /// embeds), so it covers `build.rs`, `permissions/` and `capabilities/` together.
    fn built_acl() -> tauri::utils::acl::resolved::Resolved {
        use std::collections::BTreeMap;
        use tauri::utils::acl::{capability::Capability, manifest::Manifest};

        let manifests: BTreeMap<String, Manifest> = serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/acl-manifests.json"
        )))
        .expect("acl-manifests.json");
        let capabilities: BTreeMap<String, Capability> =
            serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/capabilities.json")))
                .expect("capabilities.json");
        tauri::utils::acl::resolved::Resolved::resolve(
            &manifests,
            capabilities,
            tauri::utils::platform::Target::current(),
        )
        .expect("ACL resolves")
    }

    #[test]
    fn app_commands_outside_the_allowlist_are_refused() {
        let acl = built_acl();
        // With an app manifest (`permissions/host.toml`), Tauri checks every app command
        // against the access list and refuses ones no capability grants. Without it, every
        // registered command could be called.
        assert!(
            acl.has_app_acl,
            "Tauri does not check app commands: the app ACL manifest is missing"
        );

        // App commands are the entries without a `plugin:` prefix.
        let mut granted: Vec<&str> = acl
            .allowed_commands
            .keys()
            .map(String::as_str)
            .filter(|name| !name.starts_with("plugin:"))
            .collect();
        granted.sort_unstable();
        let registered = registered_commands(include_str!("mod.rs"));
        let refused: Vec<_> = registered
            .iter()
            .filter(|c| !granted.contains(&c.as_str()))
            .collect();
        let extra: Vec<_> = granted
            .iter()
            .filter(|c| !registered.iter().any(|r| r == *c))
            .collect();
        assert!(
            refused.is_empty() && extra.is_empty(),
            "the default capability must grant exactly the registered commands: \
             {refused:?} would be refused, {extra:?} are granted but not registered"
        );

        // Granted only to the main window's own (local) pages.
        for name in &registered {
            let grants = &acl.allowed_commands[name.as_str()];
            assert!(
                grants.iter().all(|grant| {
                    grant.context == tauri::utils::acl::ExecutionContext::Local
                        && grant.windows.iter().all(|w| w.as_str() == "main")
                        && grant.webviews.is_empty()
                }),
                "{name} is granted beyond the main window"
            );
        }

        for unlisted in ["add_gallery_item", "download_url", "not_a_command"] {
            assert!(
                !acl.allowed_commands.contains_key(unlisted),
                "{unlisted} would be callable"
            );
        }
    }

    #[test]
    fn removed_commands_stay_removed() {
        // Unused commands that let the webview write or delete files or job state, the
        // old installers and aliases, and the Creator ComfyUI window bridge (#27).
        let registered = registered_commands(include_str!("mod.rs"));
        for gone in [
            "add_gallery_item",
            "download_url",
            "create_job",
            "update_job_status",
            "free_comfy_vram",
            "list_official_blueprints",
            "get_official_blueprint",
            "install_official_blueprint",
            "cancel_blueprint_install",
            "install_lora_variant",
            "install_upscaler",
            "ensure_usdu_node",
            "ensure_supir_node",
            "supir_node_ready",
            "creator_ensure_comfy",
            "creator_open_comfy",
            "creator_capture_workflow",
            "creator_suggest_packaging",
        ] {
            assert!(!registered.iter().any(|c| c == gone), "{gone} is back");
        }
        // The data-folder move overlay still asks this one.
        assert!(registered.iter().any(|c| c == "is_data_dir_moving"));
    }

    #[test]
    fn list_parsers_read_names() {
        let src = "collect_commands![\n    a::one,\n    b::two,\n])";
        assert_eq!(registered_commands(src), vec!["one", "two"]);
        let toml = "commands.allow = [\n  \"two\",\n  \"one\"\n]";
        assert_eq!(allowed_commands(toml), vec!["one", "two"]);
    }

    #[test]
    fn sync_command_scan_sees_attributes_and_skips_async() {
        let src = "#[tauri::command]\n#[specta::specta]\npub fn quick() {}\n\
                   #[tauri::command]\npub async fn slow() {}\npub fn helper() {}\n";
        assert_eq!(sync_commands(src), vec!["quick".to_string()]);
    }
}
