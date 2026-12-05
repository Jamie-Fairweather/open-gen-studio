//! ComfyUI launch flags. [`fixed_args`] are the ones every spawn passes. [`LaunchOptions`] are
//! the ones the user picks in Settings: Low-VRAM mode, which NVIDIA card to run on, and
//! whether saved images embed the prompt. Every spawn reads the saved options; a running
//! ComfyUI keeps the ones it started with until it restarts, which the supervisor does before
//! the next GPU job (`comfy::supervisor::ensure_running`).

use crate::db::Db;
use crate::gpu::CudaCards;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

/// A ComfyUI release as `(major, minor, patch)`, e.g. `(0, 46, 0)` for v0.46.0.
pub type ComfyVersion = (u32, u32, u32);

/// First ComfyUI with `--disable-assets` (v0.40.0, PR #16884), and the one where
/// `--windows-standalone-build` started turning the assets system on (PR #16928).
const DISABLE_ASSETS_SINCE: ComfyVersion = (0, 40, 0);

/// First ComfyUI with `--disable-partner-nodes` (v0.39.0, PR #16672).
const DISABLE_PARTNER_NODES_SINCE: ComfyVersion = (0, 39, 0);

/// The ComfyUI flags every spawn passes, whatever Settings say, for the ComfyUI `version`
/// installed (`None` when it can't be read). ComfyUI refuses to start on a flag it doesn't
/// know, and an install the user hasn't updated yet keeps running until they agree to the
/// update (`commands::runtime::LaunchInstall::Update`), so newer flags only go to a ComfyUI
/// known to have them.
pub fn fixed_args(version: Option<ComfyVersion>) -> Vec<&'static str> {
    let mut args = vec![
        // Latent previews over /ws - taesd is sharper; preview-size lifts the pixel cap.
        "--preview-method",
        "taesd",
        "--preview-size",
        "1024",
        "--disable-auto-launch",
        // Keeps ComfyUI's product tips hidden, as in the official portable's launch scripts.
        "--windows-standalone-build",
        // No `--enable-manager`: nothing in the app uses ComfyUI-Manager, and it would add
        // unauthenticated "install node" endpoints on localhost.
    ];
    let has = |since: ComfyVersion| version.is_some_and(|v| v >= since);
    if has(DISABLE_ASSETS_SINCE) {
        // `--windows-standalone-build` also turns on the assets system: a file catalogue in
        // `user/comfyui.db` that scans the models, input and output folders in the background.
        // ComfyUI exits (`ASSETS_STARTUP_FAILED`) when that database is locked or damaged, e.g.
        // while the ComfyUI being restarted is still shutting down. The app never uses
        // `/api/assets`, and this flag wins over the standalone one.
        args.push("--disable-assets");
    }
    if has(DISABLE_PARTNER_NODES_SINCE) {
        // Skip loading the paid cloud nodes: the app builds graphs from core nodes only, so
        // they only slow the start and fill the log tail users see. Not the deprecated
        // `--disable-api-nodes` (now an alias for `--offline`).
        args.push("--disable-partner-nodes");
    }
    args
}

/// The version of the ComfyUI under the portable `root`, from the `comfyui_version.py` every
/// release ships (`__version__ = "0.46.0"`). `None` when the file is missing or unreadable.
pub fn installed_version(root: &Path) -> Option<ComfyVersion> {
    let src = std::fs::read_to_string(root.join("ComfyUI").join("comfyui_version.py")).ok()?;
    parse_version_py(&src)
}

/// The `__version__` in a `comfyui_version.py`.
fn parse_version_py(src: &str) -> Option<ComfyVersion> {
    let value = src.lines().find_map(|line| {
        let (lhs, rhs) = line.split_once('=')?;
        (lhs.trim() == "__version__").then(|| rhs.trim().trim_matches(['"', '\'']))
    })?;
    let mut parts = value.trim_start_matches('v').split('.');
    let mut next = || parts.next()?.trim().parse::<u32>().ok();
    Some((next()?, next()?, next().unwrap_or(0)))
}

const SETTING_LOW_VRAM: &str = "comfy_low_vram";
const SETTING_CUDA_DEVICE: &str = "comfy_cuda_device";
const SETTING_DISABLE_METADATA: &str = "comfy_disable_metadata";

/// ComfyUI's flag for the one card it may use. It sets `CUDA_VISIBLE_DEVICES`, so the spawn
/// also sets `CUDA_DEVICE_ORDER=PCI_BUS_ID` to make the number mean the card's place in PCI
/// bus order (`GpuAdapter::cuda_index`; CUDA's own order puts the fastest
/// card first). Without the flag, ComfyUI on Windows runs on CUDA's device 0 only.
pub const CUDA_DEVICE_ARG: &str = "--cuda-device";

/// ComfyUI start-up options from Settings. The default is ComfyUI's own behaviour.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptions {
    /// `--lowvram`: keep less of each model on the GPU at once. Slower, but lets 6-8 GB
    /// cards run models that otherwise run out of memory.
    pub low_vram: bool,
    /// `--cuda-device`: the only NVIDIA card ComfyUI may use, by its index
    /// (`GpuAdapter.cudaIndex`). `None` runs on the card the app detected as primary.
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
    /// `cuda` are the NVIDIA cards ComfyUI could use: none for a build that isn't NVIDIA. A
    /// chosen card that isn't among them (the card was removed, or the build changed) is left
    /// out, so ComfyUI still starts instead of finding no GPU at all. Without a usable choice,
    /// [`automatic_cuda_device`] names the card.
    pub fn args(&self, cuda: &CudaCards) -> Vec<String> {
        let mut args = Vec::new();
        if self.low_vram {
            args.push("--lowvram".to_string());
        }
        let device = match self.cuda_device {
            Some(index) if cuda.indexes.contains(&index) => Some(index),
            Some(index) => {
                log::warn!("GPU {index} chosen in Settings was not found; using the primary GPU");
                automatic_cuda_device(cuda)
            }
            None => automatic_cuda_device(cuda),
        };
        if let Some(index) = device {
            args.push(CUDA_DEVICE_ARG.to_string());
            args.push(index.to_string());
        }
        if self.disable_metadata {
            args.push("--disable-metadata".to_string());
        }
        args
    }
}

/// The card ComfyUI runs on when the user hasn't picked one: the primary NVIDIA card, the one
/// the app's VRAM numbers and model advice describe. Only named with two or more NVIDIA
/// cards, since ComfyUI on Windows otherwise takes CUDA's fastest-first device 0, which can be
/// another card. With one card (or none) ComfyUI starts as it always has.
fn automatic_cuda_device(cuda: &CudaCards) -> Option<u32> {
    if cuda.indexes.len() < 2 {
        return None;
    }
    cuda.primary.filter(|index| cuda.indexes.contains(index))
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
    use crate::gpu::{GpuAdapter, GpuVendor};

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
    fn the_pinned_comfy_gets_every_fixed_flag() {
        let pinned = parse_version_py(&format!(
            "__version__ = \"{}\"\n",
            crate::pins::COMFY_PINNED_VERSION
        ));
        assert!(
            pinned.is_some_and(|v| v >= DISABLE_ASSETS_SINCE),
            "the pin parses as a version that has both flags: {pinned:?}"
        );
        let args = fixed_args(pinned);
        // Assets off: a locked or damaged `user/comfyui.db` can't stop ComfyUI starting.
        assert!(args.contains(&"--disable-assets"));
        // Paid cloud nodes the app can't use aren't loaded.
        assert!(args.contains(&"--disable-partner-nodes"));
        // Still a standalone build (no product tips); `--disable-assets` wins over it.
        assert!(args.contains(&"--windows-standalone-build"));
        // The deprecated alias is `--offline` now, and the manager stays off.
        assert!(!args.contains(&"--disable-api-nodes"));
        assert!(!args.contains(&"--enable-manager"));
    }

    #[test]
    fn an_older_comfy_only_gets_the_flags_it_knows() {
        // v0.28.0 (the pin before v0.46.0) exits on an unknown flag.
        let old = fixed_args(Some((0, 28, 0)));
        assert!(old.contains(&"--windows-standalone-build"));
        assert!(!old.contains(&"--disable-assets"));
        assert!(!old.contains(&"--disable-partner-nodes"));
        // Partner nodes can be skipped one release before assets can be turned off.
        let v39 = fixed_args(Some((0, 39, 0)));
        assert!(v39.contains(&"--disable-partner-nodes"));
        assert!(!v39.contains(&"--disable-assets"));
        // A version that can't be read gets nothing ComfyUI could refuse.
        assert_eq!(fixed_args(None), old);
        assert!(fixed_args(Some((1, 0, 0))).contains(&"--disable-assets"));
    }

    #[test]
    fn the_version_reads_from_comfyui_version_py() {
        let shipped =
            "# This file is automatically generated by the build process when version is\n\
                       # updated in pyproject.toml.\n__version__ = \"0.46.0\"\n";
        assert_eq!(parse_version_py(shipped), Some((0, 46, 0)));
        assert_eq!(parse_version_py("__version__ = '0.40.1'"), Some((0, 40, 1)));
        assert_eq!(parse_version_py("__version__ = \"0.41\""), Some((0, 41, 0)));
        assert_eq!(parse_version_py("# no version here\n"), None);
        assert_eq!(parse_version_py("__version__ = \"main\""), None);

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ogs-comfy-version-{nanos}"));
        assert_eq!(installed_version(&dir), None, "no ComfyUI folder");
        std::fs::create_dir_all(dir.join("ComfyUI")).unwrap();
        std::fs::write(dir.join("ComfyUI").join("comfyui_version.py"), shipped).unwrap();
        assert_eq!(installed_version(&dir), Some((0, 46, 0)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The NVIDIA cards a detection finds on a PC with `adapters`
    /// (vendor, name, VRAM in MiB, CUDA index).
    fn cards(adapters: &[(GpuVendor, &str, u32, Option<u32>)]) -> CudaCards {
        let adapters: Vec<GpuAdapter> = adapters
            .iter()
            .map(|&(vendor, name, mib, cuda_index)| GpuAdapter {
                vendor,
                name: name.into(),
                memory_total: Some(format!("{mib} MiB")),
                driver_version: None,
                compute_cap: None,
                cuda_version: None,
                integrated: false,
                cuda_index,
                unsupported_reason: None,
            })
            .collect();
        crate::gpu::cuda_cards(&adapters)
    }

    const NVIDIA: GpuVendor = GpuVendor::Nvidia;

    #[test]
    fn defaults_add_no_arguments() {
        assert!(LaunchOptions::default()
            .args(&CudaCards::default())
            .is_empty());
    }

    #[test]
    fn one_nvidia_card_starts_comfy_as_before() {
        let one = cards(&[(NVIDIA, "RTX 4090", 24564, Some(0))]);
        assert!(LaunchOptions::default().args(&one).is_empty());
    }

    #[test]
    fn two_nvidia_cards_run_on_the_one_the_app_describes() {
        // The smaller card is first on the bus. CUDA's fastest-first order could put either
        // first, so the app names the card its VRAM advice is about.
        let two = cards(&[
            (NVIDIA, "RTX 3060", 12288, Some(0)),
            (NVIDIA, "RTX 4090", 24564, Some(1)),
        ]);
        assert_eq!(LaunchOptions::default().args(&two), ["--cuda-device", "1"]);
        // The primary card on bus 0 is named too: ComfyUI's own pick may not be it.
        let first = cards(&[
            (NVIDIA, "RTX 4090", 24564, Some(0)),
            (NVIDIA, "RTX 3060", 12288, Some(1)),
        ]);
        assert_eq!(
            LaunchOptions::default().args(&first),
            ["--cuda-device", "0"]
        );
    }

    #[test]
    fn an_amd_and_nvidia_mix_follows_the_nvidia_cards_only() {
        // One NVIDIA card next to a bigger AMD card: ComfyUI's only CUDA device, no flag.
        let mix = cards(&[
            (GpuVendor::Amd, "Radeon RX 7900 XTX", 24560, None),
            (NVIDIA, "RTX 4070", 12282, Some(0)),
        ]);
        assert!(LaunchOptions::default().args(&mix).is_empty());
        // Two NVIDIA cards and a bigger AMD card: the bigger NVIDIA card.
        let mix = cards(&[
            (GpuVendor::Amd, "Radeon RX 7900 XTX", 24560, None),
            (NVIDIA, "RTX 4080", 16376, Some(0)),
            (NVIDIA, "RTX 4070", 12282, Some(1)),
        ]);
        assert_eq!(LaunchOptions::default().args(&mix), ["--cuda-device", "0"]);
        // An AMD / Intel build (no CUDA cards to name) never gets the flag.
        assert!(LaunchOptions::default()
            .args(&CudaCards::default())
            .is_empty());
    }

    #[test]
    fn the_card_picked_in_settings_wins() {
        let two = cards(&[
            (NVIDIA, "RTX 3060", 12288, Some(0)),
            (NVIDIA, "RTX 4090", 24564, Some(1)),
        ]);
        let options = LaunchOptions {
            low_vram: true,
            cuda_device: Some(0),
            disable_metadata: true,
        };
        assert_eq!(
            options.args(&two),
            vec!["--lowvram", "--cuda-device", "0", "--disable-metadata"]
        );
    }

    #[test]
    fn a_picked_card_that_is_not_there_falls_back_to_the_primary_one() {
        let options = LaunchOptions {
            cuda_device: Some(2),
            ..LaunchOptions::default()
        };
        let two = cards(&[
            (NVIDIA, "RTX 3060", 12288, Some(0)),
            (NVIDIA, "RTX 4090", 24564, Some(1)),
        ]);
        assert_eq!(options.args(&two), ["--cuda-device", "1"]);
        let one = cards(&[(NVIDIA, "RTX 4090", 24564, Some(0))]);
        assert!(options.args(&one).is_empty());
        // Not an NVIDIA build: no CUDA card to pick.
        assert!(options.args(&CudaCards::default()).is_empty());
    }

    #[test]
    fn a_primary_card_without_an_index_is_not_named() {
        // nvidia-smi missed the biggest card: naming another one would be a guess.
        let partial = CudaCards {
            indexes: vec![0, 1],
            primary: None,
        };
        assert!(LaunchOptions::default().args(&partial).is_empty());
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
