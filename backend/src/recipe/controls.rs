use crate::blueprints::{BlueprintControl, ManifestFile};
use crate::recipe::defaults::{guidance_default, manifest_arch_defaults};
use serde_json::{json, Map, Value};

/// UI controls for a recipe when the manifest omits `controls[]`.
pub fn synthetic_controls(manifest: &ManifestFile) -> Vec<BlueprintControl> {
    let caps = &manifest.capabilities;
    let defaults = &manifest.defaults;
    let stock = manifest_arch_defaults(manifest);
    let mut out = vec![BlueprintControl {
        id: "prompt".into(),
        control_type: "textarea".into(),
        node_id: String::new(),
        input: String::new(),
        label: "Prompt".into(),
        group: "prompt".into(),
        default: None,
    }];
    if caps.negative {
        out.push(BlueprintControl {
            id: "negative".into(),
            control_type: "textarea".into(),
            node_id: String::new(),
            input: String::new(),
            label: "Negative prompt".into(),
            group: "prompt".into(),
            default: Some(json!("")),
        });
    }
    out.extend([
        num_control("width", "Width", "basic", defaults, json!(stock.size)),
        num_control("height", "Height", "basic", defaults, json!(stock.size)),
        num_control("seed", "Seed (0 = random)", "core", defaults, json!(0)),
        num_control("steps", "Steps", "core", defaults, json!(stock.steps)),
    ]);
    if stock.guidance.is_some() {
        // Guidance-distilled archs sample at CFG 1, so CFG is never a control. Flux
        // Schnell has no guidance input either: it gets neither.
        if let Some(guidance) = guidance_default(manifest) {
            out.push(num_control(
                "guidance",
                "Guidance",
                "core",
                defaults,
                json!(guidance),
            ));
        }
    } else {
        out.push(num_control(
            "cfg",
            "CFG",
            "core",
            defaults,
            json!(stock.cfg),
        ));
    }
    out
}

/// A number control whose default is the Blueprint's own, else `fallback`.
fn num_control(
    id: &str,
    label: &str,
    group: &str,
    defaults: &Map<String, Value>,
    fallback: Value,
) -> BlueprintControl {
    let default = defaults.get(id).cloned().unwrap_or(fallback);
    BlueprintControl {
        id: id.into(),
        control_type: "number".into(),
        node_id: String::new(),
        input: String::new(),
        label: label.into(),
        group: group.into(),
        default: Some(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest(arch: &str, defaults: Value) -> ManifestFile {
        serde_json::from_value(json!({
            "id": "t",
            "name": "T",
            "category": "image",
            "runtime": "comfyui",
            "arch": arch,
            "defaults": defaults
        }))
        .expect("manifest")
    }

    fn control(controls: &[BlueprintControl], id: &str) -> Option<Value> {
        controls
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.default.clone().unwrap())
    }

    #[test]
    fn cfg_defaults_are_floats_from_the_arch_table() {
        let controls = synthetic_controls(&manifest("qwen-image", json!({})));
        assert_eq!(control(&controls, "cfg"), Some(json!(2.5)));
        let controls = synthetic_controls(&manifest("chroma", json!({})));
        assert_eq!(control(&controls, "cfg"), Some(json!(3.5)));
        assert_eq!(control(&controls, "steps"), Some(json!(26)));
        let controls = synthetic_controls(&manifest("sd15", json!({})));
        assert_eq!(control(&controls, "width"), Some(json!(512)));
    }

    #[test]
    fn the_blueprint_default_wins_over_the_arch() {
        let controls = synthetic_controls(&manifest("sd3.5", json!({ "cfg": 1.2, "steps": 4 })));
        assert_eq!(control(&controls, "cfg"), Some(json!(1.2)));
        assert_eq!(control(&controls, "steps"), Some(json!(4)));
    }

    #[test]
    fn guidance_archs_show_guidance_not_cfg() {
        let controls = synthetic_controls(&manifest("flux2", json!({})));
        assert_eq!(control(&controls, "guidance"), Some(json!(4.0)));
        assert_eq!(control(&controls, "cfg"), None);
        let controls = synthetic_controls(&manifest("flux", json!({ "guidance": 3.0 })));
        assert_eq!(control(&controls, "guidance"), Some(json!(3.0)));
    }

    #[test]
    fn flux_schnell_has_neither_guidance_nor_cfg() {
        let controls = synthetic_controls(&manifest(
            "flux",
            json!({ "fluxVariant": "schnell", "steps": 4 }),
        ));
        assert_eq!(control(&controls, "guidance"), None);
        assert_eq!(control(&controls, "cfg"), None);
        assert_eq!(control(&controls, "steps"), Some(json!(4)));
    }
}
