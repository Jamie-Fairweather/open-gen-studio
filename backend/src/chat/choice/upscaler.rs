//! Which upscaler Chat's `upscale` tool runs. The tool has no model argument: the host
//! picks an installed one that suits the request, so the job is never refused for a model
//! that isn't installed (`upscale::check_installed`) or one that can't refine.
//!
//! When none suits, the answer is a [`NeedsModel`]: the one to install, picked the way
//! Image mode's Refine picks its first model. The chat shows it as an Install card (#463,
//! #476), since the agent can't install anything itself.

use super::missing::{ModelKind, ModelPurpose, NeedsModel};
use crate::upscale::{model_name, UpscaleKind, UpscaleModelInfo, DEFAULT_UPSCALE_ID};

/// The catalog model id the `upscale` tool runs, from the upscale catalog with what is
/// installed (`upscale::list_upscalers`). With `refine`, only plain SR models (enlarge only)
/// are picked: Ultimate SD Upscale, the refine step, runs only after one of those, never
/// after SeedVR2 or SUPIR (which restore by themselves).
///
/// Prefers this machine's default model (`is_default`), then the plain default
/// ([`DEFAULT_UPSCALE_ID`]), then the first in catalog order. Only a model whose files are
/// all installed (`ready`) is ever returned.
///
/// # Errors
/// A [`NeedsModel`] when no installed upscaler suits: none at all, or (with `refine`) none
/// that is a plain SR model. It names the one to install, chosen by the same preference
/// among the models that would suit. Its purpose is [`ModelPurpose::Refine`] only when
/// another kind is installed: without refine, any installed model would have done.
pub(crate) fn choose_upscaler(
    upscalers: &[UpscaleModelInfo],
    refine: bool,
) -> Result<String, NeedsModel> {
    let suits = |m: &&UpscaleModelInfo| !refine || m.kind == UpscaleKind::Sr;
    let preferred = |m: &&UpscaleModelInfo| (!m.is_default, m.id != DEFAULT_UPSCALE_ID);
    if let Some(m) = upscalers
        .iter()
        .filter(|m| m.ready)
        .filter(suits)
        .min_by_key(preferred)
    {
        return Ok(m.id.clone());
    }
    let (model_id, name) = upscalers
        .iter()
        .filter(suits)
        .min_by_key(preferred)
        .map_or_else(
            || {
                let name = model_name(DEFAULT_UPSCALE_ID).unwrap_or(DEFAULT_UPSCALE_ID);
                (DEFAULT_UPSCALE_ID.to_string(), name.to_string())
            },
            |m| (m.id.clone(), m.name.clone()),
        );
    let purpose = if refine && upscalers.iter().any(|m| m.ready) {
        ModelPurpose::Refine
    } else {
        ModelPurpose::Upscale
    };
    Err(NeedsModel {
        kind: ModelKind::Upscale,
        id: model_id,
        name,
        size_bytes: None,
        purpose,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blueprints::{CommercialUse, ModelLicense};

    fn model(id: &str, kind: UpscaleKind, ready: bool) -> UpscaleModelInfo {
        UpscaleModelInfo {
            id: id.into(),
            name: id.into(),
            description: String::new(),
            filename: format!("{id}.safetensors"),
            url: String::new(),
            scale: 4,
            kind,
            license: ModelLicense {
                name: "Test".into(),
                url: "https://example.com/license".into(),
                commercial_use: CommercialUse::Yes,
                terms: String::new(),
            },
            ready,
            is_default: false,
        }
    }

    fn default(mut m: UpscaleModelInfo) -> UpscaleModelInfo {
        m.is_default = true;
        m
    }

    fn needs(model_id: &str, name: &str, refine: bool) -> NeedsModel {
        NeedsModel {
            kind: ModelKind::Upscale,
            id: model_id.into(),
            name: name.into(),
            size_bytes: None,
            purpose: if refine {
                ModelPurpose::Refine
            } else {
                ModelPurpose::Upscale
            },
        }
    }

    #[test]
    fn with_no_upscaler_installed_it_names_the_machines_default_to_install() {
        let catalog = [
            default(model("seedvr2-3b", UpscaleKind::Seedvr2, false)),
            model(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, false),
        ];
        // The machine's default, as Image mode's Refine starts on it.
        assert_eq!(
            choose_upscaler(&catalog, false),
            Err(needs("seedvr2-3b", "seedvr2-3b", false))
        );
        // Refining needs a plain one: the plain default.
        assert_eq!(
            choose_upscaler(&catalog, true),
            Err(needs(DEFAULT_UPSCALE_ID, DEFAULT_UPSCALE_ID, false))
        );
        // An empty catalog still names the plain default.
        assert_eq!(
            choose_upscaler(&[], false),
            Err(needs(DEFAULT_UPSCALE_ID, "4x Nomos2 HQ DAT2", false))
        );
    }

    #[test]
    fn the_message_points_at_the_install_card_and_the_other_way() {
        assert_eq!(
            needs(DEFAULT_UPSCALE_ID, "4x Nomos2 HQ DAT2", false).message(),
            "Making a picture bigger needs 4x Nomos2 HQ DAT2, which isn't installed. The chat \
             now shows the user an Install card for 4x Nomos2 HQ DAT2. You can't install it \
             yourself. Tell the user in one short sentence that making a picture bigger needs a \
             model first, and that they can install it below, then ask again. Don't send them \
             anywhere else for it. You may also offer to make the picture again at a larger \
             size with generate_image, which makes a new picture."
        );
    }

    #[test]
    fn refine_with_only_seedvr2_installed_asks_for_a_plain_upscaler() {
        let catalog = [
            model(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, false),
            default(model("seedvr2-3b", UpscaleKind::Seedvr2, true)),
            model("supir-v0q", UpscaleKind::Supir, false),
        ];
        let err = choose_upscaler(&catalog, true).unwrap_err();
        assert_eq!(err, needs(DEFAULT_UPSCALE_ID, DEFAULT_UPSCALE_ID, true));
        assert!(
            err.message().starts_with(
                "Adding fine detail needs a plain upscaler, such as 4x-nomos2-hq-dat2, and none \
                 is installed."
            ),
            "{}",
            err.message()
        );
        // Without refine, SeedVR2 does the job.
        assert_eq!(choose_upscaler(&catalog, false), Ok("seedvr2-3b".into()));
    }

    #[test]
    fn refine_picks_an_installed_plain_upscaler_over_the_default_restorer() {
        let catalog = [
            model("4x-ultrasharp", UpscaleKind::Sr, true),
            default(model("seedvr2-3b", UpscaleKind::Seedvr2, true)),
            model(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, true),
        ];
        assert_eq!(
            choose_upscaler(&catalog, true),
            Ok(DEFAULT_UPSCALE_ID.into())
        );
        assert_eq!(choose_upscaler(&catalog, false), Ok("seedvr2-3b".into()));
    }

    #[test]
    fn the_machine_default_wins_then_the_plain_default_then_catalog_order() {
        let catalog = [
            model("4x-ultrasharp", UpscaleKind::Sr, true),
            model(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, true),
        ];
        assert_eq!(
            choose_upscaler(&catalog, false),
            Ok(DEFAULT_UPSCALE_ID.into())
        );
        let catalog = [
            model("4x-ultrasharp", UpscaleKind::Sr, true),
            model("realesrgan-x4plus", UpscaleKind::Sr, true),
        ];
        assert_eq!(choose_upscaler(&catalog, true), Ok("4x-ultrasharp".into()));
        let catalog = [
            model(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, true),
            default(model("realesrgan-x4plus", UpscaleKind::Sr, true)),
        ];
        assert_eq!(
            choose_upscaler(&catalog, true),
            Ok("realesrgan-x4plus".into())
        );
    }

    #[test]
    fn a_model_that_is_not_installed_is_never_picked() {
        let catalog = [
            default(model("seedvr2-3b", UpscaleKind::Seedvr2, false)),
            model(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, false),
            model("supir-v0q", UpscaleKind::Supir, true),
            model("4x-ultrasharp", UpscaleKind::Sr, true),
        ];
        for refine in [false, true] {
            let id = choose_upscaler(&catalog, refine).unwrap();
            assert!(
                catalog.iter().any(|m| m.id == id && m.ready),
                "{refine}: {id}"
            );
        }
        assert_eq!(choose_upscaler(&catalog, true), Ok("4x-ultrasharp".into()));
    }
}
