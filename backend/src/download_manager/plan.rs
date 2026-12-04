//! Turning a Catalog row into a queued job: the step builders rows plan with, and
//! [`enqueue_job`], which stores the job and its steps.

use super::catalog::CatalogRow;
use crate::commands::AppState;
use crate::db::{DownloadJobRow, DownloadStatus, DownloadStepKind, DownloadStepRow};
use serde_json::{json, Value};
use std::path::Path;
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

/// One step of a job, before it is stored. `spec` is what the worker reads to run it
/// (`download_steps.spec_json`).
#[derive(Debug, Clone)]
pub(crate) struct PlannedStep {
    pub(super) step_kind: DownloadStepKind,
    pub(super) label: String,
    pub(super) spec: Value,
}

/// Download `url` to `dest`, checked against `sha256` when one is pinned.
pub(super) fn http_step(
    label: String,
    url: &str,
    dest: &Path,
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
    }
}

/// Install the managed custom node `pin_id` at its pin.
pub(super) fn git_node_step(label: &str, pin_id: &str) -> PlannedStep {
    PlannedStep {
        step_kind: DownloadStepKind::GitNode,
        label: label.into(),
        spec: json!({ "pinId": pin_id }),
    }
}

/// Run the pip `action` (`qwenvl_deps`, `supir_deps`).
pub(super) fn pip_step(label: &str, action: &str) -> PlannedStep {
    PlannedStep {
        step_kind: DownloadStepKind::Pip,
        label: label.into(),
        spec: json!({ "action": action }),
    }
}

/// Other install work; `spec` names its `action` and what it needs.
pub(super) fn action_step(label: &str, spec: Value) -> PlannedStep {
    PlannedStep {
        step_kind: DownloadStepKind::Action,
        label: label.into(),
        spec,
    }
}

/// Queue a job that installs `row`, or return the unfinished job already queued for it.
/// A finished job for the same row is replaced.
///
/// # Errors
/// When the row can't be planned (see [`CatalogRow::plan`]), or the library can't be
/// written.
pub(crate) fn enqueue_job(
    app: &AppHandle,
    row: &dyn CatalogRow,
    force: bool,
) -> Result<String, String> {
    let job_key = row.key();
    let title = row.title(app);
    let planned = row.plan(app, force)?;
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
            spec: row.spec(),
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
                bytes_total: None,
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

    #[test]
    fn http_steps_never_guess_a_size_and_carry_the_pinned_hash() {
        let step = http_step(
            "a.safetensors".into(),
            "https://example.com/a",
            Path::new("models")
                .join("vae")
                .join("a.safetensors")
                .as_path(),
            Some("ab"),
        );
        assert_eq!(step.step_kind, DownloadStepKind::Http);
        assert_eq!(step.spec["url"], "https://example.com/a");
        assert_eq!(step.spec["filename"], "a.safetensors");
        assert_eq!(step.spec["sha256"], "ab");

        let unpinned = http_step("b".into(), "u", Path::new("b"), None);
        assert_eq!(unpinned.spec["sha256"], Value::Null);
    }

    #[test]
    fn each_step_builder_writes_what_its_runner_reads() {
        let node = git_node_step("SUPIR custom node", "supir");
        assert_eq!(
            (node.step_kind, node.spec["pinId"].as_str()),
            (DownloadStepKind::GitNode, Some("supir"))
        );
        let pip = pip_step("deps", "qwenvl_deps");
        assert_eq!(
            (pip.step_kind, pip.spec["action"].as_str()),
            (DownloadStepKind::Pip, Some("qwenvl_deps"))
        );
        let action = action_step("Extract", json!({ "action": "runtime_extract" }));
        assert_eq!(action.step_kind, DownloadStepKind::Action);
        assert_eq!(action.label, "Extract");
    }
}
