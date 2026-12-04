//! Light protections for Official Blueprints.
//!
//! Some Official models' licenses make the app that runs them filter what they make: the
//! Krea 2 Community License (Section 4.2) asks for "reasonable and appropriate Content
//! Filter measures", and FLUX's Kommunity license has a similar duty for commercial users.
//! Two checks apply to every Official Blueprint, and never to one the user added (a Mine
//! Blueprint is the user's own responsibility):
//!
//! - [`prompt_filter`]: a prompt that pairs children with sexual words is refused before it
//!   is queued, and again when it runs.
//! - [`image_check`]: an image made from a picture (Vary, inpaint, outpaint, style
//!   reference, ControlNet) that a nudity classifier finds explicit is blocked: never saved,
//!   ComfyUI's copy deleted. Explicit images made from a prompt alone are allowed.

pub(crate) mod image_check;
pub(crate) mod prompt_filter;
mod vit;

use crate::ipc::CatalogOrigin;
use serde_json::Value;
use std::collections::HashMap;

/// Refuse a generate from an Official Blueprint whose prompt the filter refuses. A Mine
/// Blueprint always passes.
///
/// # Errors
/// [`prompt_filter::PROMPT_REFUSED`] when the prompt is refused.
pub(crate) fn check_prompt(
    source: CatalogOrigin,
    values: &HashMap<String, Value>,
) -> Result<(), String> {
    if source != CatalogOrigin::Official {
        return Ok(());
    }
    prompt_filter::check_prompts(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_official_blueprints_filter_prompts() {
        let values = HashMap::from([("prompt".to_string(), json!("nude child"))]);
        assert_eq!(
            check_prompt(CatalogOrigin::Official, &values),
            Err(prompt_filter::PROMPT_REFUSED.to_string())
        );
        assert_eq!(check_prompt(CatalogOrigin::Mine, &values), Ok(()));
    }
}
