use super::types::DownloadSpec;
use crate::blueprints::{self, ManifestFile};
use crate::comfy;
use crate::commands::AppState;
use crate::db::{
    DownloadJobRow, DownloadKind, DownloadStatus, DownloadStepKind, DownloadStepRow,
    RuntimeInstallState,
};
use crate::loras;
use crate::model_assets::InstalledModels;
use crate::prompt_tools;
use crate::upscale;
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

use super::api::emit_snapshot;
use super::worker::notify_worker;

pub(crate) fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn spec_job_key(spec: &DownloadSpec) -> String {
    match spec {
        DownloadSpec::Blueprint { id } => format!("blueprint:{id}"),
        DownloadSpec::Lora { id, arch } => format!("lora:{id}:{arch}"),
        DownloadSpec::Upscale { id } => format!("upscale:{id}"),
        DownloadSpec::PromptTools { provider } => {
            let p = if matches!(
                provider.as_str(),
                "qwenvl" | "qwen3-vl-8b" | "enhancer" | "instruct-gguf" | "joycaption"
            ) {
                prompt_tools::QWENVL_MODEL_ID
            } else {
                provider.as_str()
            };
            format!("prompt-tools:{p}")
        }
        DownloadSpec::Runtime { engine } => format!("runtime:{engine}"),
    }
}

pub(crate) fn spec_title(spec: &DownloadSpec) -> String {
    match spec {
        DownloadSpec::Blueprint { id } => format!("Blueprint {id}"),
        DownloadSpec::Lora { id, arch } => format!("LoRA {id} ({arch})"),
        DownloadSpec::Upscale { id } => format!("Upscale {id}"),
        DownloadSpec::PromptTools { .. } => "Qwen3-VL-8B (Prompt Tools)".into(),
        DownloadSpec::Runtime { .. } => format!("ComfyUI {}", comfy::pinned_version()),
    }
}

pub(crate) fn spec_kind(spec: &DownloadSpec) -> DownloadKind {
    match spec {
        DownloadSpec::Blueprint { .. } => DownloadKind::Blueprint,
        DownloadSpec::Lora { .. } => DownloadKind::Lora,
        DownloadSpec::Upscale { .. } => DownloadKind::Upscale,
        DownloadSpec::PromptTools { .. } => DownloadKind::PromptTools,
        DownloadSpec::Runtime { .. } => DownloadKind::Runtime,
    }
}

pub(crate) fn is_ready(app: &AppHandle, spec: &DownloadSpec) -> Result<bool, String> {
    Ok(match spec {
        DownloadSpec::Blueprint { id } => {
            let detail = blueprints::get_detail(app, id)?;
            detail.models_ready >= detail.model_count
        }
        DownloadSpec::Lora { id, arch } => {
            let pack = loras::get_lora(app, id)?;
            let arch_s = arch.as_str();
            pack.variants.iter().any(|v| v.arch == arch_s && v.ready)
        }
        DownloadSpec::Upscale { id } => {
            if id == "usdu" {
                upscale::usdu_at_pin(app)
            } else if id == "supir" {
                upscale::supir_at_pin(app)
            } else {
                upscale::list_upscalers(app)?
                    .into_iter()
                    .any(|m| m.id == *id && m.ready)
            }
        }
        DownloadSpec::PromptTools { provider } => prompt_tools::provider_ready(app, provider),
        DownloadSpec::Runtime { engine } => {
            if engine != comfy::ENGINE {
                return Err(format!("unknown runtime engine: {engine}"));
            }
            // Must match the chosen GPU portable pin (e.g. nvidia vs amd), not just files on disk.
            let Ok(kind) = comfy::portable_kind_for_app(app) else {
                return Ok(false);
            };
            let state = app.state::<AppState>();
            let db = state.db.lock().map_err(|e| e.to_string())?;
            match db.get_runtime_by_engine(comfy::ENGINE)? {
                // A failed *start* doesn't count against the install; only its install state does.
                Some(rt) => {
                    rt.install_state == RuntimeInstallState::Installed
                        && comfy::portable_install_usable(&rt.install_path, kind)
                }
                None => false,
            }
        }
    })
}

#[derive(Debug, Clone)]
pub(crate) struct PlannedStep {
    step_kind: DownloadStepKind,
    label: String,
    spec: Value,
    bytes_total: Option<i64>,
}

fn http_step(
    label: String,
    url: &str,
    dest: &std::path::Path,
    sha256: Option<&str>,
) -> PlannedStep {
    // Never HEAD the network here: blocking probes during enqueue freeze the UI.
    // The worker fills bytes_total from the remote size via seed_http_totals.
    // A local file's length is no total either - it may be a leftover partial.
    PlannedStep {
        step_kind: DownloadStepKind::Http,
        label,
        spec: json!({
            "url": url,
            "dest": dest.to_string_lossy(),
            "filename": dest.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            "sha256": sha256,
        }),
        bytes_total: None,
    }
}

pub(crate) fn plan_steps(
    app: &AppHandle,
    spec: &DownloadSpec,
    force: bool,
) -> Result<Vec<PlannedStep>, String> {
    match spec {
        DownloadSpec::PromptTools { .. } => {
            let mut steps = vec![
                PlannedStep {
                    step_kind: DownloadStepKind::GitNode,
                    label: "Prompt Tools".into(),
                    spec: json!({ "pinId": "qwenvl" }),
                    bytes_total: None,
                },
                PlannedStep {
                    step_kind: DownloadStepKind::Pip,
                    label: "Python dependencies".into(),
                    spec: json!({ "action": "qwenvl_deps" }),
                    bytes_total: None,
                },
            ];
            for (filename, url, dest, sha256) in prompt_tools::qwenvl_http_files(app)? {
                steps.push(http_step(filename, &url, &dest, Some(sha256)));
            }
            Ok(steps)
        }
        DownloadSpec::Blueprint { id } => {
            let (_dir, manifest) = blueprints::load_manifest(app, id)?;
            blueprint_steps(id, &manifest, &InstalledModels::load(app)?)
        }
        DownloadSpec::Lora { id, arch } => {
            let plan = loras::variant_download(app, id, arch.as_str())?;
            Ok(vec![http_step(
                plan.filename.clone(),
                &plan.url,
                &plan.dest,
                plan.sha256.as_deref(),
            )])
        }
        DownloadSpec::Upscale { id } => {
            let mut steps = Vec::new();
            if let Some(pin) = upscale::node_pin_for_download(id) {
                steps.push(PlannedStep {
                    step_kind: DownloadStepKind::GitNode,
                    label: if pin == "usdu" {
                        "Ultimate SD Upscale".into()
                    } else {
                        "SUPIR custom node".into()
                    },
                    spec: json!({ "pinId": pin }),
                    bytes_total: None,
                });
            }
            if id != "usdu" && id != "supir" {
                for (filename, url, dest, sha256) in upscale::http_files(app, id)? {
                    steps.push(http_step(filename, &url, &dest, Some(sha256)));
                }
            }
            if steps.is_empty() {
                return Err(format!("Unknown upscale id: {id}"));
            }
            Ok(steps)
        }
        DownloadSpec::Runtime { engine } => {
            if engine != comfy::ENGINE {
                return Err(format!("unknown runtime engine: {engine}"));
            }
            let kind = comfy::portable_kind_for_app(app)?;
            let pin = comfy::resolve_portable_download(kind)?;
            let dest = comfy::portable_archive_path(app, kind)?;
            let ver = comfy::pinned_version();
            Ok(vec![
                http_step(
                    format!("Download ComfyUI {ver} ({})", kind.as_str()),
                    pin.url,
                    &dest,
                    Some(pin.sha256),
                ),
                PlannedStep {
                    step_kind: DownloadStepKind::Action,
                    label: "Extract".into(),
                    spec: json!({
                        "action": "runtime_extract",
                        "engine": engine,
                        "force": force,
                    }),
                    bytes_total: None,
                },
                PlannedStep {
                    step_kind: DownloadStepKind::Action,
                    label: "Configure".into(),
                    spec: json!({
                        "action": "runtime_configure",
                        "engine": engine,
                        "force": force,
                    }),
                    bytes_total: None,
                },
                PlannedStep {
                    step_kind: DownloadStepKind::Action,
                    label: "Install Python packages".into(),
                    spec: json!({ "action": "runtime_python_deps", "engine": engine }),
                    bytes_total: None,
                },
                PlannedStep {
                    step_kind: DownloadStepKind::Action,
                    label: "Install extensions".into(),
                    spec: json!({ "action": "runtime_extensions", "engine": engine }),
                    bytes_total: None,
                },
            ])
        }
    }
}

/// Steps for a Blueprint install: clone its custom nodes (when it has any), then one http
/// step per model that has a download URL.
///
/// A file with no URL is one the user places by hand. When any such file is missing the
/// install is refused, naming the files to put in place: otherwise the job would finish
/// and the Blueprint would still never be ready. A Blueprint with nothing else to do is
/// refused rather than queued as a job that does nothing.
fn blueprint_steps(
    id: &str,
    manifest: &ManifestFile,
    installed: &InstalledModels,
) -> Result<Vec<PlannedStep>, String> {
    let mut steps = Vec::new();
    if !manifest.custom_nodes.is_empty() {
        steps.push(PlannedStep {
            step_kind: DownloadStepKind::Action,
            label: "Install custom nodes".into(),
            spec: json!({ "action": "blueprint_nodes", "id": id }),
            bytes_total: None,
        });
    }
    let mut missing_local = Vec::new();
    for model in &manifest.models {
        if model.url.trim().is_empty() {
            if !blueprints::model_is_ready(model, installed) {
                missing_local.push(format!(
                    "models/{}/{}",
                    model.path.trim_end_matches(['/', '\\']),
                    model.filename
                ));
            }
            continue;
        }
        let dest = blueprints::model_dest(installed.root(), model)?;
        steps.push(http_step(
            model.filename.clone(),
            &model.url,
            &dest,
            model.sha256.as_deref(),
        ));
    }
    if !missing_local.is_empty() {
        let (these, files) = if missing_local.len() == 1 {
            ("this file", "it")
        } else {
            ("these files", "them")
        };
        return Err(format!(
            "{} needs {these} that it can't download: {}. Put {files} in place yourself, \
             then install again.",
            manifest.name,
            missing_local.join(", ")
        ));
    }
    if steps.is_empty() {
        return Err(format!("{} has nothing to install", manifest.name));
    }
    Ok(steps)
}

pub(crate) fn enrich_title(app: &AppHandle, spec: &DownloadSpec) -> String {
    match spec {
        DownloadSpec::Blueprint { id } => blueprints::get_detail(app, id)
            .map(|b| b.name)
            .unwrap_or_else(|_| spec_title(spec)),
        DownloadSpec::Lora { id, arch } => loras::get_lora(app, id)
            .map(|p| format!("{} ({arch})", p.name))
            .unwrap_or_else(|_| spec_title(spec)),
        DownloadSpec::Upscale { id } => {
            if id == "usdu" {
                "Ultimate SD Upscale".into()
            } else if id == "supir" {
                "SUPIR".into()
            } else {
                upscale::list_upscalers(app)
                    .ok()
                    .and_then(|list| list.into_iter().find(|m| m.id == *id))
                    .map(|m| m.name)
                    .unwrap_or_else(|| spec_title(spec))
            }
        }
        DownloadSpec::Runtime { .. } => format!("ComfyUI {}", comfy::pinned_version()),
        DownloadSpec::PromptTools { .. } => spec_title(spec),
    }
}

pub(crate) fn enqueue_job(
    app: &AppHandle,
    spec: &DownloadSpec,
    force: bool,
) -> Result<String, String> {
    let job_key = spec_job_key(spec);
    let title = enrich_title(app, spec);
    let kind = spec_kind(spec);
    let planned = plan_steps(app, spec, force)?;
    let ts = now_secs();
    let job_id = Uuid::new_v4().to_string();

    {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        if let Some(existing) = db.get_download_job_by_key(&job_key)? {
            if !existing.status.is_finished() {
                return Ok(existing.id);
            }
            // Terminal job with same key - allow re-enqueue by deleting old row.
            let _ = db.delete_download_job(&existing.id);
        }
        let sort = db.next_download_sort_order()?;
        db.insert_download_job(&DownloadJobRow {
            id: job_id.clone(),
            job_key,
            title,
            kind,
            status: DownloadStatus::Queued,
            error: None,
            sort_order: sort,
            created_at: ts,
            updated_at: ts,
            started_at: None,
            finished_at: None,
        })?;
        for (i, step) in planned.iter().enumerate() {
            db.insert_download_step(&DownloadStepRow {
                id: Uuid::new_v4().to_string(),
                job_id: job_id.clone(),
                idx: i as i64,
                step_kind: step.step_kind,
                label: step.label.clone(),
                spec_json: step.spec.to_string(),
                status: DownloadStatus::Queued,
                bytes_done: 0,
                bytes_total: step.bytes_total,
                error: None,
                updated_at: ts,
            })?;
        }
    }
    notify_worker();
    emit_snapshot(app);
    Ok(job_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(custom_nodes: Value, models: Value) -> ManifestFile {
        serde_json::from_value(json!({
            "id": "pack",
            "name": "Test Pack",
            "category": "image",
            "runtime": "comfyui",
            "customNodes": custom_nodes,
            "models": models,
        }))
        .unwrap()
    }

    fn model(path: &str, filename: &str, url: &str) -> Value {
        json!({ "path": path, "filename": filename, "url": url })
    }

    /// An empty ledger for a models folder that does not exist, so nothing on disk affects
    /// the plan.
    fn empty() -> InstalledModels {
        InstalledModels::empty(&std::env::temp_dir().join("ogs-plan-missing-models-root"))
    }

    /// A models folder holding the user-placed file `loras/local.safetensors`.
    fn with_local_file(tag: &str) -> (std::path::PathBuf, InstalledModels) {
        let root = crate::user_packs::tests::temp_root(tag);
        std::fs::create_dir_all(root.join("loras")).unwrap();
        std::fs::write(root.join("loras").join("local.safetensors"), b"mine").unwrap();
        let installed = InstalledModels::empty(&root);
        (root, installed)
    }

    #[test]
    fn blueprint_plan_is_custom_nodes_then_one_http_step_per_download() {
        let m = manifest(
            json!([{ "name": "node", "url": "https://example.com/node.git" }]),
            json!([
                model("vae", "a.safetensors", "https://example.com/a"),
                model("loras/", "local.safetensors", ""),
                model("unet", "b.safetensors", "https://example.com/b"),
            ]),
        );
        let (root, installed) = with_local_file("plan-steps");

        let steps = blueprint_steps("pack", &m, &installed).unwrap();

        let kinds: Vec<_> = steps.iter().map(|s| s.step_kind).collect();
        assert_eq!(
            kinds,
            [
                DownloadStepKind::Action,
                DownloadStepKind::Http,
                DownloadStepKind::Http
            ]
        );
        assert_eq!(steps[0].spec["action"], "blueprint_nodes");
        assert_eq!(steps[1].spec["url"], "https://example.com/a");
        assert_eq!(steps[2].spec["url"], "https://example.com/b");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn blueprint_http_steps_carry_the_pinned_sha256() {
        let sha = "ab".repeat(32);
        let mut pinned = model("vae", "a.safetensors", "https://example.com/a");
        pinned["sha256"] = json!(sha);
        let m = manifest(
            json!([]),
            json!([
                pinned,
                model("unet", "b.safetensors", "https://example.com/b")
            ]),
        );

        let steps = blueprint_steps("pack", &m, &empty()).unwrap();

        // The worker checks the download against this before the file counts as installed.
        assert_eq!(steps[0].spec["sha256"], json!(sha));
        assert_eq!(steps[1].spec["sha256"], Value::Null);
    }

    #[test]
    fn missing_local_only_file_fails_the_install_even_with_downloads() {
        // BP-18: this used to queue the downloads, "finish", and never be ready.
        let m = manifest(
            json!([]),
            json!([
                model("vae", "a.safetensors", "https://example.com/a"),
                model("checkpoints/", "mine.safetensors", "  "),
            ]),
        );

        let err = blueprint_steps("pack", &m, &empty()).unwrap_err();

        assert_eq!(
            err,
            "Test Pack needs this file that it can't download: \
             models/checkpoints/mine.safetensors. Put it in place yourself, then install again."
        );
    }

    #[test]
    fn local_only_blueprint_is_refused_with_every_missing_file() {
        let m = manifest(
            json!([]),
            json!([
                model("checkpoints/", "mine.safetensors", ""),
                model("loras", "local.safetensors", ""),
                model("vae", "also.safetensors", ""),
            ]),
        );
        let (root, installed) = with_local_file("plan-local-only");

        let err = blueprint_steps("pack", &m, &installed).unwrap_err();

        assert!(err.contains("needs these files"), "{err}");
        assert!(err.contains("models/checkpoints/mine.safetensors"), "{err}");
        assert!(err.contains("models/vae/also.safetensors"), "{err}");
        assert!(
            !err.contains("local.safetensors"),
            "present file listed: {err}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn blueprint_with_nothing_left_to_do_is_refused() {
        let err = blueprint_steps("pack", &manifest(json!([]), json!([])), &empty()).unwrap_err();
        assert_eq!(err, "Test Pack has nothing to install");

        // Every file is user-placed and already there.
        let (root, installed) = with_local_file("plan-nothing");
        let m = manifest(json!([]), json!([model("loras", "local.safetensors", "")]));
        let err = blueprint_steps("pack", &m, &installed).unwrap_err();
        assert_eq!(err, "Test Pack has nothing to install");
        let _ = std::fs::remove_dir_all(&root);
    }
}
