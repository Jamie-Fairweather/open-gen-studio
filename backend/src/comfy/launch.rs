//! ComfyUI launch options the user picks in Settings: Low-VRAM mode, which NVIDIA card to
//! run on, and whether saved images embed the prompt. Every spawn reads the saved options; a
//! running ComfyUI keeps the ones it started with until it restarts, which the supervisor does
//! before the next GPU job (`comfy::supervisor::ensure_running`).

use crate::db::Db;
use serde::{Deserialize, Serialize};
use specta::Type;

const SETTING_LOW_VRAM: &str = "comfy_low_vram";
const SETTING_CUDA_DEVICE: &str = "comfy_cuda_device";
const SETTING_DISABLE_METADATA: &str = "comfy_disable_metadata";

/// ComfyUI's flag for the one card it may use. It sets `CUDA_VISIBLE_DEVICES`, so the spawn
/// also sets `CUDA_DEVICE_ORDER=PCI_BUS_ID` to make the number mean the card's `nvidia-smi`
/// index (CUDA's own order puts the fastest card first).
pub const CUDA_DEVICE_ARG: &str = "--cuda-device";

/// ComfyUI start-up options from Settings. The default is ComfyUI's own behaviour.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptions {
    /// `--lowvram`: keep less of each model on the GPU at once. Slower, but lets 6-8 GB
    /// cards run models that otherwise run out of memory.
    pub low_vram: bool,
    /// `--cuda-device`: the only NVIDIA card ComfyUI may use, by its `nvidia-smi` index
    /// (`GpuAdapter.cudaIndex`). `None` lets ComfyUI pick.
    pub cuda_device: Option<u32>,
    /// `--disable-metadata`: saved PNGs don't carry the prompt and node graph, nor the record
    /// the app writes into gallery images (`gallery_record`). The gallery keeps its own copy in
    /// the library, so Reuse and the info panel still work.
    pub disable_metadata: bool,
}

impl LaunchOptions {
    /// The saved options. A value that doesn't read back is ComfyUI's default.
    ///
    /// # Errors
    /// The settings table can't be read.
    pub fn load(db: &Db) -> Result<Self, String> {
        Ok(Self {
            low_vram: flag(db.get_setting(SETTING_LOW_VRAM)?),
            cuda_device: db
                .get_setting(SETTING_CUDA_DEVICE)?
                .and_then(|v| v.trim().parse().ok()),
            disable_metadata: flag(db.get_setting(SETTING_DISABLE_METADATA)?),
        })
    }

    /// Save these options for the next ComfyUI start.
    ///
    /// # Errors
    /// The settings table can't be written.
    pub fn save(&self, db: &Db) -> Result<(), String> {
        db.set_setting(SETTING_LOW_VRAM, flag_value(self.low_vram))?;
        match self.cuda_device {
            Some(index) => db.set_setting(SETTING_CUDA_DEVICE, &index.to_string())?,
            None => db.delete_setting(SETTING_CUDA_DEVICE)?,
        }
        db.set_setting(SETTING_DISABLE_METADATA, flag_value(self.disable_metadata))
    }

    /// Forget the chosen card: after a GPU vendor change its number meant another card.
    ///
    /// # Errors
    /// The settings table can't be written.
    pub fn forget_cuda_device(db: &Db) -> Result<(), String> {
        db.delete_setting(SETTING_CUDA_DEVICE)
    }

    /// The extra ComfyUI arguments for these options.
    ///
    /// `cuda_cards` are the `nvidia-smi` indexes ComfyUI could use: empty for a build that
    /// isn't NVIDIA, `None` when GPU detection hasn't run yet this launch. A chosen card that
    /// isn't among them is left out (the card was removed, or the build changed), so ComfyUI
    /// still starts on the card it would pick instead of finding no GPU at all.
    pub fn args(&self, cuda_cards: Option<&[u32]>) -> Vec<String> {
        let mut args = Vec::new();
        if self.low_vram {
            args.push("--lowvram".to_string());
        }
        if let Some(index) = self.cuda_device {
            if cuda_cards.is_none_or(|cards| cards.contains(&index)) {
                args.push(CUDA_DEVICE_ARG.to_string());
                args.push(index.to_string());
            } else {
                log::warn!("GPU {index} chosen in Settings was not found; ComfyUI picks the GPU");
            }
        }
        if self.disable_metadata {
            args.push("--disable-metadata".to_string());
        }
        args
    }
}

/// The launch options Settings shows: the saved ones, and the ones the running ComfyUI started
/// with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ComfyLaunchState {
    /// What the next start uses.
    pub saved: LaunchOptions,
    /// What the running ComfyUI started with; `None` while it isn't running.
    pub running: Option<LaunchOptions>,
    /// ComfyUI runs with other options than the saved ones. It restarts with the saved ones
    /// before the next GPU job, or now if the user asks.
    pub restart_needed: bool,
}

impl ComfyLaunchState {
    /// The state for `saved` options and the `running` ComfyUI's.
    pub fn new(saved: LaunchOptions, running: Option<LaunchOptions>) -> Self {
        let restart_needed = running.as_ref().is_some_and(|r| *r != saved);
        Self {
            saved,
            running,
            restart_needed,
        }
    }
}

fn flag(value: Option<String>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn flag_value(on: bool) -> &'static str {
    if on {
        "1"
    } else {
        "0"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (Db, std::path::PathBuf) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ogs-launch-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        (Db::open(&dir).unwrap(), dir)
    }

    #[test]
    fn defaults_add_no_arguments() {
        assert!(LaunchOptions::default().args(None).is_empty());
    }

    #[test]
    fn each_option_becomes_its_comfy_flag() {
        let options = LaunchOptions {
            low_vram: true,
            cuda_device: Some(1),
            disable_metadata: true,
        };
        assert_eq!(
            options.args(Some(&[0, 1])),
            vec!["--lowvram", "--cuda-device", "1", "--disable-metadata"]
        );
        // Detection hasn't run yet: trust the saved card.
        assert_eq!(
            options.args(None),
            vec!["--lowvram", "--cuda-device", "1", "--disable-metadata"]
        );
    }

    #[test]
    fn a_card_that_is_not_there_is_left_out() {
        let options = LaunchOptions {
            cuda_device: Some(2),
            ..LaunchOptions::default()
        };
        assert!(options.args(Some(&[0, 1])).is_empty());
        // Not an NVIDIA build: no CUDA card to pick.
        assert!(options.args(Some(&[])).is_empty());
    }

    #[test]
    fn options_round_trip_through_the_settings_table() {
        let (db, dir) = temp_db();
        assert_eq!(LaunchOptions::load(&db).unwrap(), LaunchOptions::default());

        let options = LaunchOptions {
            low_vram: true,
            cuda_device: Some(1),
            disable_metadata: true,
        };
        options.save(&db).unwrap();
        assert_eq!(LaunchOptions::load(&db).unwrap(), options);

        LaunchOptions::forget_cuda_device(&db).unwrap();
        assert_eq!(
            LaunchOptions::load(&db).unwrap(),
            LaunchOptions {
                cuda_device: None,
                ..options
            }
        );

        LaunchOptions::default().save(&db).unwrap();
        assert_eq!(LaunchOptions::load(&db).unwrap(), LaunchOptions::default());
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_restart_is_needed_only_when_the_running_options_differ() {
        let low = LaunchOptions {
            low_vram: true,
            ..LaunchOptions::default()
        };
        assert!(!ComfyLaunchState::new(low.clone(), None).restart_needed);
        assert!(!ComfyLaunchState::new(low.clone(), Some(low.clone())).restart_needed);
        assert!(ComfyLaunchState::new(low, Some(LaunchOptions::default())).restart_needed);
    }
}
