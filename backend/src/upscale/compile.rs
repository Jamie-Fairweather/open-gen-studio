use crate::model_assets::InstalledModels;
use crate::upscale::catalog::CatalogEntry;
use crate::upscale::types::{
    UpscaleCompileOpts, UpscaleKind, DEFAULT_UPSCALE_ID, SUPIR_SDXL_FILENAME,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use tauri::AppHandle;

/// The `values.upscale` object and the catalog model it names (the default when unset).
fn requested_model(
    raw: &Value,
) -> Result<(&serde_json::Map<String, Value>, &'static CatalogEntry), String> {
    let obj = raw
        .as_object()
        .ok_or_else(|| "upscale value must be an object".to_string())?;
    let model_id = obj
        .get("modelId")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_UPSCALE_ID);
    Ok((obj, super::catalog::catalog_entry(model_id)?))
}

/// Error unless `entry`'s weight files (and SUPIR's companion SDXL) are installed.
fn check_model_files(installed: &InstalledModels, entry: &CatalogEntry) -> Result<(), String> {
    if entry.kind == UpscaleKind::Supir {
        if !super::catalog::sdxl_ready(installed) {
            return Err(format!(
                "SUPIR companion SDXL ({SUPIR_SDXL_FILENAME}) is not installed - install SUPIR from Refine"
            ));
        }
        if !super::catalog::file_ready(installed, entry) {
            return Err(format!(
                "SUPIR model '{}' is not installed - install it from Refine or the Models library",
                entry.name
            ));
        }
    } else if !super::catalog::file_ready(installed, entry) {
        return Err(format!(
            "Upscale model '{}' is not installed - install it from Refine or the Models library",
            entry.name
        ));
    }
    Ok(())
}

/// Error unless the model files `values.upscale` asks for are installed, so a generate that
/// would fail is refused when it is queued. Custom nodes are not checked: the job installs
/// USDU and SUPIR itself when it runs.
pub fn check_installed(app: &AppHandle, values: &HashMap<String, Value>) -> Result<(), String> {
    let Some(raw) = values.get("upscale") else {
        return Ok(());
    };
    let (_obj, entry) = requested_model(raw)?;
    check_model_files(&InstalledModels::load(app)?, entry)
}

/// Resolve `values.upscale` → fills filename / scale / kind; verifies files/nodes.
pub fn resolve_for_generate(
    app: &AppHandle,
    values: &mut HashMap<String, Value>,
) -> Result<(), String> {
    let Some(raw) = values.get("upscale").cloned() else {
        return Ok(());
    };
    let (obj, entry) = requested_model(&raw)?;
    let mut usdu = obj.get("usdu").and_then(|v| v.as_bool()).unwrap_or(false);
    let installed = InstalledModels::load(app)?;

    if entry.kind == UpscaleKind::Supir {
        usdu = false;
        if !super::nodes::supir_installed(app) {
            return Err(
                "SUPIR custom node is not installed - install a SUPIR model from Refine first"
                    .into(),
            );
        }
    }
    check_model_files(&installed, entry)?;

    if usdu && !super::nodes::usdu_installed(app) {
        return Err(
            "Ultimate SD Upscale is not installed - turn on the toggle to install, or install from Refine"
                .into(),
        );
    }

    let mut resolved = json!({
        "modelId": entry.id,
        "filename": entry.filename,
        "scale": entry.scale,
        "kind": entry.kind.as_str(),
        "usdu": usdu,
    });
    if entry.kind == UpscaleKind::Supir {
        resolved["sdxlFilename"] = json!(SUPIR_SDXL_FILENAME);
    }
    // Preserve optional USDU refine knobs from the client.
    for key in ["usduScale", "usduSteps", "usduDenoise"] {
        if let Some(v) = obj.get(key) {
            resolved[key] = v.clone();
        }
    }
    values.insert("upscale".into(), resolved);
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
    let sdxl_filename = obj
        .get("sdxlFilename")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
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
    Some(UpscaleCompileOpts {
        filename,
        scale,
        kind,
        usdu,
        sdxl_filename,
        usdu_scale,
        usdu_steps,
        usdu_denoise,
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
    fn model_files_must_be_installed() {
        let root = temp_root("upscale-files");
        let sr = super::super::catalog::catalog_entry(DEFAULT_UPSCALE_ID).unwrap();
        let supir = super::super::catalog::catalog_entry("supir-v0q").unwrap();

        let err = check_model_files(&InstalledModels::empty(&root), sr).unwrap_err();
        assert!(err.contains("is not installed"), "{err}");
        let sr_rel = format!("upscale_models/{}", sr.filename);
        assert!(check_model_files(&installed_with(&root, &[sr_rel]), sr).is_ok());

        // SUPIR needs its companion SDXL as well as its own weights.
        let supir_rel = format!("checkpoints/{}", supir.filename);
        let err = check_model_files(
            &installed_with(&root, std::slice::from_ref(&supir_rel)),
            supir,
        )
        .unwrap_err();
        assert!(err.contains(SUPIR_SDXL_FILENAME), "{err}");
        let sdxl_rel = format!("checkpoints/{SUPIR_SDXL_FILENAME}");
        let err = check_model_files(
            &installed_with(&root, std::slice::from_ref(&sdxl_rel)),
            supir,
        )
        .unwrap_err();
        assert!(err.contains("SUPIR model"), "{err}");
        assert!(check_model_files(&installed_with(&root, &[sdxl_rel, supir_rel]), supir).is_ok());

        let _ = fs::remove_dir_all(&root);
    }
}
