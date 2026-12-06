//! Which Blueprints can Edit a picture: decided by capability (the arch's profile and the
//! Blueprint's `flowType`), never by a fixed list, so a Mine Blueprint on an arch that edits
//! counts like an Official one.

use crate::blueprints::Blueprint;
use crate::media::MediaCategory;
use crate::recipe::{arch_profile, edit_method, RecipeArch};

/// Whether a Blueprint of `arch` and `flow_type` (manifest strings) can edit a picture from
/// words: the same check the compiler makes before it builds an edit
/// ([`crate::recipe::edit_method`], from `edit` / `edit_needs_edit_flow` in the arch's
/// profile). An unknown arch can't. `frontend/lib/vary.ts editSupported` answers the same,
/// which `edit_support.json` checks in both languages.
pub(crate) fn edit_supported(arch: &str, flow_type: &str) -> bool {
    RecipeArch::parse(arch).is_some_and(|arch| edit_method(&arch_profile(arch), flow_type).is_ok())
}

/// True when every model `blueprint` needs is downloaded (or it needs none): the same rule
/// as `frontend/lib/blueprint-helpers.ts isInstalled`.
pub(crate) fn is_installed(blueprint: &Blueprint) -> bool {
    blueprint.model_count == 0 || blueprint.models_ready >= blueprint.model_count
}

/// The installed image Blueprints of `blueprints` that can edit ([`edit_supported`]), Mine
/// ones included, in the order given (the Catalog's). Like `frontend/lib/vary.ts
/// editBlueprints`.
pub(crate) fn edit_blueprints(blueprints: &[Blueprint]) -> Vec<&Blueprint> {
    blueprints
        .iter()
        .filter(|bp| {
            bp.category == MediaCategory::Image
                && is_installed(bp)
                && edit_supported(&bp.arch, &bp.flow_type)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::test_blueprint;
    use super::*;
    use crate::ipc::CatalogOrigin;
    use crate::recipe::RecipeFlow;
    use serde::Deserialize;

    /// The shared fixture `frontend/lib/vary-edit-support.test.ts` reads too.
    const EDIT_SUPPORT: &str = include_str!("edit_support.json");

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        arch: String,
        flow_type: String,
        edit_supported: bool,
    }

    #[derive(Deserialize)]
    struct Fixture {
        cases: Vec<Case>,
    }

    fn cases() -> Vec<Case> {
        serde_json::from_str::<Fixture>(EDIT_SUPPORT)
            .expect("edit_support.json parses")
            .cases
    }

    #[test]
    fn edit_supported_matches_the_shared_fixture() {
        let cases = cases();
        assert!(!cases.is_empty());
        for case in &cases {
            assert_eq!(
                edit_supported(&case.arch, &case.flow_type),
                case.edit_supported,
                "{:?} / {:?}",
                case.arch,
                case.flow_type
            );
        }
    }

    #[test]
    fn the_shared_fixture_lists_every_arch_with_every_flow_type() {
        let cases = cases();
        let flows = std::iter::once("").chain(RecipeFlow::ALL.iter().map(|f| f.as_str()));
        for flow in flows {
            for arch in RecipeArch::ALL {
                assert!(
                    cases
                        .iter()
                        .any(|c| c.arch == arch.as_str() && c.flow_type == flow),
                    "edit_support.json has no case for {arch} / {flow:?}"
                );
            }
        }
    }

    #[test]
    fn a_mine_flux2_blueprint_can_edit() {
        let mut mine = test_blueprint("my-flux2", "flux2", "txt2img");
        mine.source = CatalogOrigin::Mine;
        let blueprints = [mine];
        let ids: Vec<_> = edit_blueprints(&blueprints)
            .iter()
            .map(|bp| bp.id.as_str())
            .collect();
        assert_eq!(ids, ["my-flux2"]);
    }

    #[test]
    fn a_qwen_image_blueprint_can_edit_only_when_made_to() {
        let mut mine_edit = test_blueprint("my-qwen-edit", "qwen-image", "edit");
        mine_edit.source = CatalogOrigin::Mine;
        let blueprints = [
            test_blueprint("qwen-image-2512", "qwen-image", "txt2img"),
            test_blueprint("qwen-image-old", "qwen-image", ""),
            test_blueprint("qwen-image-edit-2511", "qwen-image", "edit"),
            mine_edit,
        ];
        let ids: Vec<_> = edit_blueprints(&blueprints)
            .iter()
            .map(|bp| bp.id.as_str())
            .collect();
        assert_eq!(ids, ["qwen-image-edit-2511", "my-qwen-edit"]);
    }

    #[test]
    fn only_installed_image_blueprints_are_offered() {
        let mut downloading = test_blueprint("flux2-dev", "flux2", "txt2img");
        downloading.model_count = 3;
        downloading.models_ready = 2;
        let mut video = test_blueprint("flux2-video", "flux2", "txt2img");
        video.category = MediaCategory::Video;
        let mut no_models = test_blueprint("flux3-image-klein", "flux3", "txt2img");
        no_models.model_count = 0;
        no_models.models_ready = 0;
        let blueprints = [
            downloading,
            video,
            test_blueprint("z-image-turbo", "z-image", "txt2img"),
            no_models,
        ];
        let ids: Vec<_> = edit_blueprints(&blueprints)
            .iter()
            .map(|bp| bp.id.as_str())
            .collect();
        assert_eq!(ids, ["flux3-image-klein"]);
    }
}
