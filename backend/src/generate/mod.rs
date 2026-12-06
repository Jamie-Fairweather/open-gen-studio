mod api;
mod batch;
mod comfy_error;
mod controlnet;
mod gallery;
mod img2img;
mod keep_untouched;
mod queue;
mod reuse;
mod run;
mod segment;
mod style_reference;
mod types;
mod upscale;
mod wait;
mod wildcards;

pub use api::{
    cancel_prompt, free_vram, interrupt, missing_node_types, missing_nodes_error, queue_prompt,
};
pub use batch::{plan_batch, BATCH_MAX};
pub(crate) use gallery::ensure_under_gallery;
pub use gallery::{
    ensure_gallery_thumbnails, gallery_dir, thumbnails_dir, write_gallery_thumbnail,
};
pub(crate) use img2img::{allowed_input, is_input_image};
pub use queue::{queue_generate, QueueGenerate};
#[cfg(test)]
pub(crate) use queue::{queue_generate_on, tests as queue_tests};
pub use reuse::find_reuse_images;
pub use run::{check_before_queue, resolve_random_seeds, run_generate, GenerateOutput};
pub use segment::{
    queue_remove_background, queue_select_mask, run_remove_background, run_select_mask,
    SelectMaskOutcome, REMOVE_BACKGROUND_LABEL, SELECT_MASK_LABEL,
};
#[expect(
    unused_imports,
    reason = "the chat tool host (#404) queues these with a chat ref"
)]
pub use segment::{queue_remove_background_for_chat, queue_select_mask_for_chat};
#[expect(
    unused_imports,
    reason = "the chat tool host (#404) queues these with a chat ref"
)]
pub use upscale::queue_upscale_for_chat;
pub use upscale::{queue_upscale, run_upscale};
pub use wait::{cleanup_job_previews, clear_live_previews, wait_for_text, TextOutputs};
pub(crate) use wait::{connect_comfy_ws, ComfySocket};

use crate::db::{Job, JobKind};
use tauri::AppHandle;

/// Put a job of `kind` on the GPU queue. A job Chat queued (`for_chat`) goes next in line,
/// ahead of waiting Image-mode work ([`crate::gpu_jobs::enqueue_next`]), so a turn never
/// waits behind a batch; any other job goes to the back.
fn enqueue_job(
    app: &AppHandle,
    kind: JobKind,
    params_json: &str,
    label: String,
    for_chat: bool,
) -> Result<Job, String> {
    if for_chat {
        crate::gpu_jobs::enqueue_next(app, kind, params_json, label)
    } else {
        crate::gpu_jobs::enqueue(app, kind, params_json, label)
    }
}

#[cfg(test)]
mod tests {
    use super::gallery::{comfy_disk_path, next_gallery_dest};
    use super::types::ComfyImageRef;
    use crate::db::{Db, RuntimeInstall, RuntimeInstallState, RuntimeStatus};
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use uuid::Uuid;

    /// A throwaway library: its DB and today's gallery folder. Removed on drop.
    struct Library {
        db: Db,
        root: PathBuf,
        day: PathBuf,
    }

    impl Library {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("oga-gal-{}", Uuid::new_v4().simple()));
            let day = root.join("gallery").join("2026-12-04");
            fs::create_dir_all(&day).unwrap();
            let db = Db::open(&root).unwrap();
            Self { db, root, day }
        }

        /// Close the DB and open it again, as an app restart does.
        fn restart(&mut self) {
            self.db.close_disk().unwrap();
            self.db = Db::open(&self.root).unwrap();
        }

        /// The path the next saved image gets, as `save_run_images` asks for it.
        fn next(&self, prefix: &str, ext: &str) -> PathBuf {
            next_gallery_dest(&self.day, prefix, ext, |folder, prefix, at_least| {
                self.db.next_gallery_number(folder, prefix, at_least)
            })
            .unwrap()
        }

        /// The next path, with a file written there (an image saved).
        fn save(&self, prefix: &str) -> PathBuf {
            let path = self.next(prefix, "png");
            touch(&path);
            path
        }
    }

    impl Drop for Library {
        fn drop(&mut self) {
            let _ = self.db.close_disk();
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn touch(path: &Path) {
        fs::File::create(path).unwrap().write_all(b"x").unwrap();
    }

    fn name(path: &Path) -> &str {
        path.file_name().unwrap().to_str().unwrap()
    }

    #[test]
    fn gallery_dest_increments_comfy_counter() {
        let lib = Library::new();
        let first = lib.save("krea2-turbo");
        assert_eq!(name(&first), "krea2-turbo_00001_.png");
        // Legacy collision names must not break the sequence.
        touch(&lib.day.join("krea2-turbo_00001_2.png"));
        assert_eq!(name(&lib.save("krea2-turbo")), "krea2-turbo_00002_.png");
        // Each prefix counts on its own.
        assert_eq!(name(&lib.save("flux")), "flux_00001_.png");
    }

    #[test]
    fn deleting_the_newest_image_never_frees_its_name() {
        let mut lib = Library::new();
        lib.save("krea2-turbo");
        let newest = lib.save("krea2-turbo");
        assert_eq!(name(&newest), "krea2-turbo_00002_.png");
        fs::remove_file(&newest).unwrap();
        assert_eq!(name(&lib.save("krea2-turbo")), "krea2-turbo_00003_.png");

        // Not after a restart either.
        let newest = lib.save("krea2-turbo");
        assert_eq!(name(&newest), "krea2-turbo_00004_.png");
        fs::remove_file(&newest).unwrap();
        lib.restart();
        assert_eq!(name(&lib.save("krea2-turbo")), "krea2-turbo_00005_.png");
    }

    #[test]
    fn a_folder_from_before_the_counter_carries_on_after_its_files() {
        let lib = Library::new();
        touch(&lib.day.join("krea2-turbo_00007_.png"));
        // Another file type with the same stem would share its thumbnail.
        touch(&lib.day.join("krea2-turbo_00009_.webp"));
        assert_eq!(
            name(&lib.next("krea2-turbo", "png")),
            "krea2-turbo_00010_.png"
        );
    }

    #[test]
    fn a_number_handed_out_is_gone_even_if_its_save_failed() {
        let lib = Library::new();
        lib.save("img");
        // Handed out, but nothing was written (the download failed).
        assert_eq!(name(&lib.next("img", "png")), "img_00002_.png");
        assert_eq!(name(&lib.next("img", "png")), "img_00003_.png");
        // A file copied in by hand past the counter is never overwritten.
        touch(&lib.day.join("img_00005_.png"));
        assert_eq!(name(&lib.next("img", "png")), "img_00006_.png");
    }

    fn runtime() -> RuntimeInstall {
        RuntimeInstall {
            id: "r1".into(),
            engine: "comfyui".into(),
            version: "x".into(),
            install_path: r"C:\ComfyUI_windows_portable".into(),
            port: Some(8188),
            install_state: RuntimeInstallState::Installed,
            status: RuntimeStatus::Running,
            error: None,
            last_start_error: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn image(subfolder: &str, filename: &str) -> ComfyImageRef {
        ComfyImageRef {
            filename: filename.into(),
            subfolder: subfolder.into(),
            image_type: "output".into(),
        }
    }

    #[test]
    fn comfy_path_under_output() {
        let path = comfy_disk_path(&runtime(), &image("", "krea2-turbo_00001_.png")).unwrap();
        assert!(
            path.ends_with(r"ComfyUI\output\krea2-turbo_00001_.png")
                || path.ends_with("ComfyUI/output/krea2-turbo_00001_.png")
        );
        let nested = comfy_disk_path(&runtime(), &image("a/b", "x.png")).unwrap();
        assert!(nested.ends_with(
            ["ComfyUI", "output", "a", "b", "x.png"]
                .iter()
                .collect::<std::path::PathBuf>()
        ));
    }

    #[test]
    fn comfy_path_refuses_anything_that_leaves_the_folder() {
        for (subfolder, filename) in [
            ("..", "x.png"),
            ("a/../..", "x.png"),
            ("a//b", "x.png"),
            // Root-relative, drive and UNC paths would replace the folder instead of nesting.
            (r"\Windows", "x.png"),
            (r"C:\Windows", "x.png"),
            ("C:x", "x.png"),
            (r"\\server\share", "x.png"),
            ("", ".."),
            ("", "a/x.png"),
            ("", r"a\x.png"),
            ("", "C:x.png"),
            ("", ""),
        ] {
            assert_eq!(
                comfy_disk_path(&runtime(), &image(subfolder, filename)),
                None,
                "{subfolder:?} / {filename:?}"
            );
        }
    }
}
