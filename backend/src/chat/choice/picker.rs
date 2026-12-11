//! The model picker in Chat's composer (#494): which Blueprints it offers, which one a new
//! thread starts with, and the check a pick passes before it is saved.
//!
//! The picker lists only installed image Blueprints that can edit ([`edit_blueprints`]),
//! Official and Mine alike, so every model a chat runs on can make new pictures and edit
//! them.

use crate::blueprints::Blueprint;
use crate::media::MediaCategory;

use super::blueprint::{choose_edit_blueprint, Choice};
use super::edit::{edit_blueprints, edit_supported, is_installed};
use super::missing::NeedsModel;

/// Said when a pick names a Blueprint the app doesn't list.
pub(crate) const PICK_GONE: &str =
    "That Blueprint is no longer in the Catalog. Pick another model.";

/// The Blueprint a new thread starts with, from the last model picked in Chat (`last_pick`),
/// the Image tab's active Blueprint (`image_tab`) and the Blueprints the app lists
/// (`blueprints`, in Catalog order). In order:
/// 1. the last pick, while it is installed and can edit;
/// 2. the Image tab's, when it is installed and can edit;
/// 3. the first installed one that can edit ([`edit_blueprints`]);
/// 4. with none installed that can edit, the Image tab's, as before the picker, so new
///    pictures still come from the model the user chose there.
///
/// `None` when there is none of these: the thread's tools then pick for themselves.
pub(crate) fn new_thread_blueprint(
    last_pick: Option<&str>,
    image_tab: Option<&str>,
    blueprints: &[Blueprint],
) -> Option<String> {
    let capable = edit_blueprints(blueprints);
    let can_edit = |id: &&str| capable.iter().any(|bp| bp.id == *id);
    let image_tab = image_tab.map(str::trim).filter(|id| !id.is_empty());
    last_pick
        .filter(can_edit)
        .or_else(|| image_tab.filter(can_edit))
        .or_else(|| capable.first().map(|bp| bp.id.as_str()))
        .or(image_tab)
        .map(str::to_string)
}

/// Blueprint `id` from `blueprints`, when the picker may hold it: an installed image
/// Blueprint that can edit.
///
/// # Errors
/// A plain line saying why not: it is gone ([`PICK_GONE`]), doesn't make pictures, isn't
/// installed yet, or can't edit.
pub(crate) fn check_pick<'a>(
    id: &str,
    blueprints: &'a [Blueprint],
) -> Result<&'a Blueprint, String> {
    let bp = blueprints
        .iter()
        .find(|bp| bp.id == id)
        .ok_or_else(|| PICK_GONE.to_string())?;
    if bp.category != MediaCategory::Image {
        return Err(format!(
            "{} doesn't make pictures, so Chat can't use it.",
            bp.name
        ));
    }
    if !is_installed(bp) {
        return Err(format!(
            "{} isn't installed yet. Install it first.",
            bp.name
        ));
    }
    if !edit_supported(&bp.arch, &bp.flow_type) {
        return Err(format!(
            "{} can't edit pictures, so Chat can't use it.",
            bp.name
        ));
    }
    Ok(bp)
}

/// The Blueprint the composer offers to install when the picker has nothing to list (no
/// installed Blueprint can edit), for a thread on Blueprint `current` (`None`: none, or no
/// chat open), from `blueprints` and the detected VRAM in GB: the one an Edit would offer
/// ([`choose_edit_blueprint`]'s [`Choice::Install`]), so the same licence and VRAM rules
/// pick it. `None` when one that can edit is installed, or the Catalog lists none.
pub(crate) fn edit_install(
    current: Option<&str>,
    blueprints: &[Blueprint],
    vram_gb: Option<f64>,
) -> Option<NeedsModel> {
    let current = current.and_then(|id| blueprints.iter().find(|bp| bp.id == id));
    match choose_edit_blueprint(current, blueprints, vram_gb) {
        Choice::Install(needs) => Some(needs),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_blueprint;
    use super::*;
    use crate::ipc::CatalogOrigin;

    fn bps() -> Vec<Blueprint> {
        let mut downloading = test_blueprint("flux2-dev", "flux2", "txt2img");
        downloading.models_ready = 0;
        let mut mine = test_blueprint("my-qwen-edit", "qwen-image", "edit");
        mine.source = CatalogOrigin::Mine;
        vec![
            test_blueprint("z-image-turbo", "z-image", "txt2img"),
            downloading,
            test_blueprint("flux2-klein-4b", "flux2", "txt2img"),
            mine,
        ]
    }

    #[test]
    fn a_new_thread_starts_with_the_last_pick_then_the_image_tabs_then_the_first_that_edits() {
        let bps = bps();
        let pick = |last, image| new_thread_blueprint(last, image, &bps);
        // The last pick wins while it can edit.
        assert_eq!(
            pick(Some("my-qwen-edit"), Some("flux2-klein-4b")).as_deref(),
            Some("my-qwen-edit")
        );
        // Gone, not installed or unable to edit: the Image tab's, when it can edit.
        for last in [Some("gone"), Some("flux2-dev"), Some("z-image-turbo"), None] {
            assert_eq!(
                pick(last, Some("my-qwen-edit")).as_deref(),
                Some("my-qwen-edit"),
                "{last:?}"
            );
        }
        // The Image tab's can't edit either: the first installed one that can.
        assert_eq!(
            pick(Some("gone"), Some("z-image-turbo")).as_deref(),
            Some("flux2-klein-4b")
        );
        assert_eq!(pick(None, None).as_deref(), Some("flux2-klein-4b"));
        assert_eq!(pick(None, Some("  ")).as_deref(), Some("flux2-klein-4b"));
    }

    #[test]
    fn with_none_installed_that_can_edit_a_new_thread_keeps_the_image_tabs() {
        let bps = [test_blueprint("z-image-turbo", "z-image", "txt2img")];
        assert_eq!(
            new_thread_blueprint(Some("flux2-klein-4b"), Some("z-image-turbo"), &bps).as_deref(),
            Some("z-image-turbo")
        );
        assert_eq!(
            new_thread_blueprint(Some("flux2-klein-4b"), None, &bps),
            None
        );
        assert_eq!(new_thread_blueprint(None, Some(" "), &[]), None);
    }

    #[test]
    fn only_installed_image_blueprints_that_can_edit_pass_the_check() {
        let mut bps = bps();
        let mut video = test_blueprint("flux2-video", "flux2", "txt2img");
        video.category = MediaCategory::Video;
        bps.push(video);
        assert_eq!(
            check_pick("flux2-klein-4b", &bps).unwrap().id,
            "flux2-klein-4b"
        );
        assert_eq!(check_pick("my-qwen-edit", &bps).unwrap().id, "my-qwen-edit");
        assert_eq!(check_pick("gone", &bps).unwrap_err(), PICK_GONE);
        assert_eq!(
            check_pick("flux2-dev", &bps).unwrap_err(),
            "flux2-dev isn't installed yet. Install it first."
        );
        assert_eq!(
            check_pick("z-image-turbo", &bps).unwrap_err(),
            "z-image-turbo can't edit pictures, so Chat can't use it."
        );
        assert_eq!(
            check_pick("flux2-video", &bps).unwrap_err(),
            "flux2-video doesn't make pictures, so Chat can't use it."
        );
    }

    #[test]
    fn with_none_that_can_edit_the_edit_blueprint_to_install_is_offered() {
        use super::super::missing::ModelPurpose;
        let mut klein = test_blueprint("flux2-klein-4b", "flux2", "txt2img");
        klein.models_ready = 0;
        let mut bps = vec![test_blueprint("z-image-turbo", "z-image", "txt2img"), klein];
        let needs = edit_install(Some("z-image-turbo"), &bps, None).unwrap();
        assert_eq!(needs.id, "flux2-klein-4b");
        assert_eq!(needs.purpose, ModelPurpose::Edit);
        assert_eq!(
            edit_install(None, &bps, Some(8.0)).map(|n| n.id).as_deref(),
            Some("flux2-klein-4b")
        );
        // Installed: nothing to offer.
        bps[1].models_ready = 1;
        assert_eq!(edit_install(None, &bps, None), None);
        // Nothing in the Catalog can edit: nothing to offer either.
        assert_eq!(edit_install(None, &bps[..1], None), None);
    }
}
