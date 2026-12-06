//! Which upscaler Chat's `upscale` tool runs. The tool has no model argument: the host
//! picks an installed one that suits the request, so the job is never refused for a model
//! that isn't installed (`upscale::check_installed`) or one that can't refine.

use crate::upscale::{model_name, UpscaleKind, UpscaleModelInfo, DEFAULT_UPSCALE_ID};

/// The plain upscaler a message suggests installing.
fn suggested_name() -> &'static str {
    model_name(DEFAULT_UPSCALE_ID).unwrap_or(DEFAULT_UPSCALE_ID)
}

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
/// A plain message for the agent to pass on when no installed upscaler suits: none at all,
/// or (with `refine`) none that is a plain SR model.
pub(crate) fn choose_upscaler(
    upscalers: &[UpscaleModelInfo],
    refine: bool,
) -> Result<String, String> {
    if !upscalers.iter().any(|m| m.ready) {
        return Err(format!(
            "No upscaler is installed. Install one from the Models library, such as {}.",
            suggested_name()
        ));
    }
    let chosen = upscalers
        .iter()
        .filter(|m| m.ready && (!refine || m.kind == UpscaleKind::Sr))
        .min_by_key(|m| (!m.is_default, m.id != DEFAULT_UPSCALE_ID));
    match chosen {
        Some(m) => Ok(m.id.clone()),
        None => Err(format!(
            "Refining needs a plain upscaler, such as {}, and none is installed. Install one from the Models library, or upscale without refining.",
            suggested_name()
        )),
    }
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

    #[test]
    fn with_no_upscaler_installed_the_message_says_what_to_install() {
        let catalog = [
            default(model("seedvr2-3b", UpscaleKind::Seedvr2, false)),
            model(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, false),
        ];
        for refine in [false, true] {
            assert_eq!(
                choose_upscaler(&catalog, refine),
                Err("No upscaler is installed. Install one from the Models library, such as 4x Nomos2 HQ DAT2.".into())
            );
        }
        assert!(choose_upscaler(&[], false).is_err());
    }

    #[test]
    fn refine_with_only_seedvr2_installed_asks_for_a_plain_upscaler() {
        let catalog = [
            model(DEFAULT_UPSCALE_ID, UpscaleKind::Sr, false),
            default(model("seedvr2-3b", UpscaleKind::Seedvr2, true)),
            model("supir-v0q", UpscaleKind::Supir, false),
        ];
        assert_eq!(
            choose_upscaler(&catalog, true),
            Err("Refining needs a plain upscaler, such as 4x Nomos2 HQ DAT2, and none is installed. Install one from the Models library, or upscale without refining.".into())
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
