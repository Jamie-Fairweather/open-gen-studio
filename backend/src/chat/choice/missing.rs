//! The model a chat tool needs that isn't installed (#476): what the chat's Install card
//! offers, and what the model hears about it.
//!
//! Every v1 tool stops on a [`NeedsModel`] when its model is missing, instead of a plain
//! message that sends the user off to find it:
//! - `remove_background`, and `inpaint`'s Select by name: WeVisOne-VL
//!   ([`NeedsModel::segmentation`]);
//! - `upscale`, and `generate_image` with `upscale`: the upscaler
//!   [`super::upscaler::choose_upscaler`] names;
//! - `edit_image`: the Blueprint [`super::blueprint::recommend_blueprint`] picks, when no
//!   installed one can Edit;
//! - `generate_image` and `inpaint`: the thread's Blueprint when it isn't installed, or the
//!   one to install when the thread has none and none is installed.
//!
//! The agent never installs anything. The card does, through the same Catalog install
//! Image mode uses (with its token and licence dialogs), and the user then asks again.

use crate::blueprints::Blueprint;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Which Catalog list a missing model installs from: the `kind` of the `DownloadSpec` its
/// install asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum ModelKind {
    /// A Blueprint (its models and custom nodes).
    Blueprint,
    /// An upscale model.
    Upscale,
    /// A ControlNet, style reference or Select by name model (WeVisOne-VL).
    ControlModel,
}

/// What a missing model was needed for, so the card and the model can say it in words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ModelPurpose {
    /// `generate_image`: making new pictures.
    Generate,
    /// `edit_image`: changing a picture.
    Edit,
    /// `inpaint`: repainting an area, on the thread's Blueprint.
    Inpaint,
    /// `inpaint`'s first step: finding the area to repaint.
    SelectArea,
    /// `remove_background`.
    RemoveBackground,
    /// `upscale`, or `generate_image` made smaller and then upscaled.
    Upscale,
    /// `upscale` with `refine`, which only a plain upscaler does.
    Refine,
}

impl ModelPurpose {
    /// The step, as a sentence starts it: "Removing the background".
    pub(crate) fn step(self) -> &'static str {
        match self {
            Self::Generate => "Making pictures",
            Self::Edit => "Editing pictures",
            Self::Inpaint => "Repainting an area",
            Self::SelectArea => "Finding the area to repaint",
            Self::RemoveBackground => "Removing the background",
            Self::Upscale => "Making a picture bigger",
            Self::Refine => "Adding fine detail",
        }
    }
}

/// A model a tool needs that isn't installed: the chat shows an Install card for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NeedsModel {
    /// The Catalog list it installs from.
    pub(crate) kind: ModelKind,
    /// Its id in that list, as the Catalog's install takes it.
    pub(crate) id: String,
    /// Its name, as the screens show it.
    pub(crate) name: String,
    /// Its download size in bytes, when the app knows it.
    pub(crate) size_bytes: Option<u64>,
    /// What it was needed for.
    pub(crate) purpose: ModelPurpose,
}

impl NeedsModel {
    /// WeVisOne-VL, the model Select by name and Remove background run
    /// ([`crate::control_models::segmentation_entry`]), needed for `purpose`.
    pub(crate) fn segmentation(purpose: ModelPurpose) -> Self {
        let entry = crate::control_models::segmentation_entry();
        Self {
            kind: ModelKind::ControlModel,
            id: entry.id.to_string(),
            name: entry.name.to_string(),
            size_bytes: None,
            purpose,
        }
    }

    /// Blueprint `blueprint`, needed for `purpose`.
    pub(crate) fn blueprint(blueprint: &Blueprint, purpose: ModelPurpose) -> Self {
        Self {
            kind: ModelKind::Blueprint,
            id: blueprint.id.clone(),
            name: blueprint.name.clone(),
            size_bytes: blueprint.total_size_bytes,
            purpose,
        }
    }

    /// What the model hears: what is missing, that the chat shows an Install card for it,
    /// that it can't install it itself, and how to tell the user in a short, plain line.
    /// For an upscale, also the other way to a bigger picture.
    pub(crate) fn message(&self) -> String {
        let step = self.purpose.step();
        let name = &self.name;
        let missing = if self.purpose == ModelPurpose::Refine {
            format!("{step} needs a plain upscaler, such as {name}, and none is installed.")
        } else {
            format!("{step} needs {name}, which isn't installed.")
        };
        let mut msg = format!(
            "{missing} The chat now shows the user an Install card for {name}. You can't \
             install it yourself. Tell the user in one short sentence that {} needs a model \
             first, and that they can install it below, then ask again. Don't send them \
             anywhere else for it.",
            step.to_lowercase()
        );
        if matches!(self.purpose, ModelPurpose::Upscale | ModelPurpose::Refine) {
            msg.push_str(
                " You may also offer to make the picture again at a larger size with \
                 generate_image, which makes a new picture.",
            );
        }
        msg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_PURPOSES: [ModelPurpose; 7] = [
        ModelPurpose::Generate,
        ModelPurpose::Edit,
        ModelPurpose::Inpaint,
        ModelPurpose::SelectArea,
        ModelPurpose::RemoveBackground,
        ModelPurpose::Upscale,
        ModelPurpose::Refine,
    ];

    fn needs(purpose: ModelPurpose) -> NeedsModel {
        NeedsModel {
            kind: ModelKind::Upscale,
            id: "m".into(),
            name: "Model M".into(),
            size_bytes: None,
            purpose,
        }
    }

    #[test]
    fn the_message_is_short_plain_and_points_only_at_the_install_card() {
        assert_eq!(
            NeedsModel::segmentation(ModelPurpose::RemoveBackground).message(),
            "Removing the background needs WeVisOne-VL 4B, which isn't installed. The chat now \
             shows the user an Install card for WeVisOne-VL 4B. You can't install it yourself. \
             Tell the user in one short sentence that removing the background needs a model \
             first, and that they can install it below, then ask again. Don't send them \
             anywhere else for it."
        );
        // The wording rule (#476): every message points at the card, says the agent can't
        // install, and never sends the user to the Models library or the Catalog.
        for purpose in ALL_PURPOSES {
            let msg = needs(purpose).message();
            for want in [
                "shows the user an Install card for Model M",
                "You can't install it yourself.",
                "install it below, then ask again",
            ] {
                assert!(msg.contains(want), "{purpose:?}: {want}: {msg}");
            }
            for never in ["Models library", "Catalog", "I can install", "I'll install"] {
                assert!(!msg.contains(never), "{purpose:?}: {never}: {msg}");
            }
            assert!(!msg.contains("  "), "{purpose:?}: {msg}");
        }
    }

    #[test]
    fn only_an_upscale_offers_a_larger_new_picture_instead() {
        for purpose in ALL_PURPOSES {
            let offers = needs(purpose).message().contains("generate_image");
            assert_eq!(
                offers,
                matches!(purpose, ModelPurpose::Upscale | ModelPurpose::Refine),
                "{purpose:?}"
            );
        }
        assert!(needs(ModelPurpose::Refine)
            .message()
            .starts_with("Adding fine detail needs a plain upscaler, such as Model M"));
    }

    #[test]
    fn kinds_and_purposes_serialize_as_the_screens_read_them() {
        assert_eq!(
            serde_json::to_string(&ModelKind::ControlModel).unwrap(),
            r#""control-model""#
        );
        assert_eq!(
            serde_json::to_string(&ModelPurpose::RemoveBackground).unwrap(),
            r#""removeBackground""#
        );
    }
}
