use crate::model_assets::InstalledModels;
use crate::upscale::catalog::{companion, CatalogEntry};
use crate::upscale::types::{
    UpscaleCompileOpts, UpscaleKind, UpscaleRequest, UpscaleTarget, DEFAULT_UPSCALE_ID,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use tauri::AppHandle;

/// The `values.upscale` request and the catalog model it names (the default when unset).
fn requested_model(raw: &Value) -> Result<(UpscaleRequest, &'static CatalogEntry), String> {
    let request =
        UpscaleRequest::deserialize(raw).map_err(|e| format!("invalid upscale settings: {e}"))?;
    let model_id = if request.model_id.is_empty() {
        DEFAULT_UPSCALE_ID
    } else {
        request.model_id.as_str()
    };
    let entry = super::catalog::catalog_entry(model_id)?;
    Ok((request, entry))
}

/// Error unless `entry`'s weight files (and the companion file SUPIR or SeedVR2 runs with)
/// are installed.
fn check_model_files(installed: &InstalledModels, entry: &CatalogEntry) -> Result<(), String> {
    if let Some(c) = companion(entry.kind) {
        if !super::catalog::companion_ready(installed, entry.kind) {
            return Err(format!(
                "{} needs its {} ({}), which is not installed - install {} from Refine",
                entry.name, c.label, c.filename, entry.name
            ));
        }
    }
    if !super::catalog::file_ready(installed, entry) {
        return Err(format!(
            "Upscale model '{}' is not installed - install it from Refine or the Models library",
            entry.name
        ));
    }
    Ok(())
}

/// Error unless the model files `values.upscale` asks for are installed, so a generate that
/// would fail is refused when it is queued. Custom nodes are not checked: the job installs
/// Ultimate SD Upscale itself when it runs.
pub fn check_installed(app: &AppHandle, values: &HashMap<String, Value>) -> Result<(), String> {
    let Some(raw) = values.get("upscale") else {
        return Ok(());
    };
    let (_request, entry) = requested_model(raw)?;
    check_model_files(&InstalledModels::load(app)?, entry)
}

/// Resolve `values.upscale` → fills filename / scale / kind; verifies the model files.
///
/// Ultimate SD Upscale's custom node is not checked here: the generate run installs it
/// right after compiling a graph that needs it.
pub fn resolve_for_generate(
    app: &AppHandle,
    values: &mut HashMap<String, Value>,
) -> Result<(), String> {
    let Some(raw) = values.get("upscale") else {
        return Ok(());
    };
    let (request, entry) = requested_model(raw)?;
    check_model_files(&InstalledModels::load(app)?, entry)?;
    values.insert("upscale".into(), resolved_upscale(&request, entry));
    Ok(())
}

/// Key of the resolved `values.upscale` that names the companion file (SUPIR's SDXL
/// checkpoint, SeedVR2's VAE).
const COMPANION_KEY: &str = "companionFilename";

/// The resolved `values.upscale` for `request` on catalog model `entry`.
fn resolved_upscale(request: &UpscaleRequest, entry: &CatalogEntry) -> Value {
    // SUPIR and SeedVR2 do their own refining; USDU applies to plain SR models only.
    let usdu = request.usdu && entry.kind == UpscaleKind::Sr;
    let mut resolved = json!({
        "modelId": entry.id,
        "filename": entry.filename,
        "scale": entry.scale,
        "kind": entry.kind.as_str(),
        "usdu": usdu,
    });
    if let Some(c) = companion(entry.kind) {
        resolved[COMPANION_KEY] = json!(c.filename);
    }
    // Preserve optional USDU refine knobs from the client.
    if let Some(v) = request.usdu_scale {
        resolved["usduScale"] = json!(v);
    }
    if let Some(v) = request.usdu_steps {
        resolved["usduSteps"] = json!(v);
    }
    if let Some(v) = request.usdu_denoise {
        resolved["usduDenoise"] = json!(v);
    }
    if let Some(target) = request.target {
        resolved[TARGET_KEY] = json!(target);
    }
    resolved
}

/// Key of the resolved `values.upscale` that holds the exact finished size
/// ([`UpscaleRequest::target`]).
const TARGET_KEY: &str = "target";

/// Key of the resolved `values.upscale` that names an Upscale job's input image.
const SOURCE_IMAGE_KEY: &str = "sourceImage";

/// Make the resolved `values.upscale` enlarge `filename` (an image in ComfyUI's `input`
/// folder) instead of a sampled image. Only an Upscale job calls this, after
/// [`resolve_for_generate`]; a generate's request can't carry it, because resolving rebuilds
/// `values.upscale` from [`UpscaleRequest`].
///
/// # Errors
/// When `values.upscale` is missing or not an object (not resolved yet).
pub fn set_source_image(values: &mut HashMap<String, Value>, filename: &str) -> Result<(), String> {
    let upscale = values
        .get_mut("upscale")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "no upscale settings to run".to_string())?;
    upscale.insert(SOURCE_IMAGE_KEY.into(), json!(filename));
    Ok(())
}

/// Read resolved upscale options from compile values (after resolve_for_generate).
pub fn parse_upscale_opts(values: &HashMap<String, Value>) -> Option<UpscaleCompileOpts> {
    let obj = values.get("upscale")?.as_object()?;
    let filename = obj.get("filename")?.as_str()?.to_string();
    if filename.is_empty() {
        return None;
    }
    let scale = obj
        .get("scale")
        .and_then(|v| v.as_u64())
        .unwrap_or(4)
        .max(1) as u32;
    let kind = obj
        .get("kind")
        .and_then(|v| v.as_str())
        .map(UpscaleKind::from_str)
        .unwrap_or(UpscaleKind::Sr);
    let usdu =
        obj.get("usdu").and_then(|v| v.as_bool()).unwrap_or(false) && kind == UpscaleKind::Sr;
    let companion_filename = obj
        .get(COMPANION_KEY)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    // USDU enlarge: only 2× or 4× from the UI; ignore other values.
    let usdu_scale = obj
        .get("usduScale")
        .and_then(|v| v.as_u64().or_else(|| v.as_i64().map(|n| n as u64)))
        .map(|n| if n >= 4 { 4u32 } else { 2u32 });
    let usdu_steps = obj
        .get("usduSteps")
        .and_then(|v| v.as_i64().or_else(|| v.as_u64().map(|n| n as i64)))
        .map(|n| n.clamp(1, 40));
    let usdu_denoise = obj
        .get("usduDenoise")
        .and_then(|v| v.as_f64())
        .map(|n| n.clamp(0.05, 0.75));
    let source_image = obj
        .get(SOURCE_IMAGE_KEY)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    // A zero side would make ComfyUI keep that side's ratio instead of the size asked for.
    let target = obj
        .get(TARGET_KEY)
        .and_then(|v| UpscaleTarget::deserialize(v).ok())
        .filter(|t| t.width > 0 && t.height > 0);
    Some(UpscaleCompileOpts {
        filename,
        scale,
        kind,
        usdu,
        companion_filename,
        usdu_scale,
        usdu_steps,
        usdu_denoise,
        source_image,
        target,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{asset_key, ModelAsset};
    use crate::user_packs::tests::temp_root;
    use std::fs;
    use std::path::Path;

    /// A ledger that records `rels` (under `root`) as downloaded, each written to disk.
    fn installed_with(root: &Path, rels: &[String]) -> InstalledModels {
        let rows = rels.iter().map(|rel| {
            let dest = root.join(rel);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::write(&dest, b"weights").unwrap();
            ModelAsset {
                rel_path: asset_key(rel).unwrap(),
                url: String::new(),
                size: 7,
                sha256: None,
                completed_at: 0,
            }
        });
        InstalledModels::new(root.to_path_buf(), rows.collect::<Vec<_>>())
    }

    #[test]
    fn requested_model_defaults_and_rejects_unknown_ids() {
        let (_, entry) = requested_model(&json!({ "usdu": true })).unwrap();
        assert_eq!(entry.id, DEFAULT_UPSCALE_ID);
        let (_, entry) = requested_model(&json!({ "modelId": "supir-v0q" })).unwrap();
        assert_eq!(entry.kind, UpscaleKind::Supir);
        let err = requested_model(&json!({ "modelId": "gone" })).unwrap_err();
        assert!(err.contains("Unknown upscale model"), "{err}");
        assert!(requested_model(&json!("4x-ultrasharp")).is_err());
    }

    #[test]
    fn an_upscale_jobs_source_image_reaches_the_compile_options() {
        let mut values = HashMap::from([(
            "upscale".to_string(),
            json!({ "filename": "4x.pth", "scale": 4, "kind": "sr" }),
        )]);
        assert_eq!(parse_upscale_opts(&values).unwrap().source_image, None);
        set_source_image(&mut values, "oga_upscale_1.png").unwrap();
        let opts = parse_upscale_opts(&values).unwrap();
        assert_eq!(opts.source_image.as_deref(), Some("oga_upscale_1.png"));
        assert_eq!(opts.filename, "4x.pth");
        // Nothing resolved to point at.
        assert!(set_source_image(&mut HashMap::new(), "a.png").is_err());
    }

    #[test]
    fn the_finished_size_reaches_the_compile_options() {
        let entry = super::super::catalog::catalog_entry(DEFAULT_UPSCALE_ID).unwrap();
        let target = UpscaleTarget {
            width: 3840,
            height: 2160,
        };
        let request = UpscaleRequest {
            target: Some(target),
            ..UpscaleRequest::default()
        };
        let resolved = resolved_upscale(&request, entry);
        assert_eq!(resolved["target"], json!({ "width": 3840, "height": 2160 }));
        let values = HashMap::from([("upscale".to_string(), resolved)]);
        assert_eq!(parse_upscale_opts(&values).unwrap().target, Some(target));
        // Without one, the upscaler's own size stands.
        let values = HashMap::from([(
            "upscale".to_string(),
            resolved_upscale(&UpscaleRequest::default(), entry),
        )]);
        assert_eq!(parse_upscale_opts(&values).unwrap().target, None);
        // A zero side is no size.
        let values = HashMap::from([(
            "upscale".to_string(),
            json!({ "filename": "4x.pth", "target": { "width": 0, "height": 2160 } }),
        )]);
        assert_eq!(parse_upscale_opts(&values).unwrap().target, None);
    }

    #[test]
    fn model_files_must_be_installed() {
        use crate::upscale::types::{SEEDVR2_VAE_FILENAME, SUPIR_SDXL_FILENAME};
        let root = temp_root("upscale-files");
        let sr = super::super::catalog::catalog_entry(DEFAULT_UPSCALE_ID).unwrap();

        let err = check_model_files(&InstalledModels::empty(&root), sr).unwrap_err();
        assert!(err.contains("is not installed"), "{err}");
        let sr_rel = format!("upscale_models/{}", sr.filename);
        assert!(check_model_files(&installed_with(&root, &[sr_rel]), sr).is_ok());

        // SUPIR needs its SDXL checkpoint, SeedVR2 its VAE, as well as their own weights.
        for (id, weights, companion) in [
            (
                "supir-v0q",
                "model_patches/SUPIR-v0Q_fp16.safetensors",
                format!("checkpoints/{SUPIR_SDXL_FILENAME}"),
            ),
            (
                "seedvr2-3b",
                "diffusion_models/seedvr2_3b_int8_convrot.safetensors",
                format!("vae/{SEEDVR2_VAE_FILENAME}"),
            ),
        ] {
            let entry = super::super::catalog::catalog_entry(id).unwrap();
            let weights = weights.to_string();
            let err = check_model_files(
                &installed_with(&root, std::slice::from_ref(&weights)),
                entry,
            )
            .unwrap_err();
            let file = companion.rsplit('/').next().unwrap();
            assert!(err.contains(file), "{err}");
            let err = check_model_files(
                &installed_with(&root, std::slice::from_ref(&companion)),
                entry,
            )
            .unwrap_err();
            assert!(err.contains(entry.name), "{err}");
            assert!(
                check_model_files(&installed_with(&root, &[companion, weights]), entry).is_ok()
            );
            let _ = fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn the_resolved_upscale_names_each_kinds_companion_and_drops_usdu() {
        let request = UpscaleRequest {
            usdu: true,
            ..UpscaleRequest::default()
        };
        let resolve = |id: &str| {
            let entry = super::super::catalog::catalog_entry(id).unwrap();
            let values =
                HashMap::from([("upscale".to_string(), resolved_upscale(&request, entry))]);
            parse_upscale_opts(&values).unwrap()
        };

        let sr = resolve(DEFAULT_UPSCALE_ID);
        assert!(sr.usdu);
        assert_eq!(sr.companion_filename, None);

        let supir = resolve("supir-v0q");
        assert_eq!(supir.kind, UpscaleKind::Supir);
        assert!(!supir.usdu, "SUPIR refines by itself");
        assert_eq!(
            supir.companion_filename.as_deref(),
            Some(crate::upscale::SUPIR_SDXL_FILENAME)
        );

        let seedvr2 = resolve("seedvr2-7b-sharp");
        assert_eq!(seedvr2.kind, UpscaleKind::Seedvr2);
        assert!(!seedvr2.usdu, "SeedVR2 refines by itself");
        assert_eq!(seedvr2.scale, 2);
        assert_eq!(
            seedvr2.filename,
            "seedvr2_7b_sharp_int8_convrot.safetensors"
        );
        assert_eq!(
            seedvr2.companion_filename.as_deref(),
            Some(crate::upscale::SEEDVR2_VAE_FILENAME)
        );
    }
}
