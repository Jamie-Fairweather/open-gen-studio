use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

use crate::comfy;
use crate::download;
use crate::git;
use crate::ipc::CatalogOrigin;
use crate::model_assets::InstalledModels;
use crate::pins::{MANAGED_NODES, NODE_PIN_MARKER};
use crate::providers::HfAccess;
use crate::safe_path;
use crate::upscale;

use super::types::{CustomNodeDep, LicenseAcceptance, ManifestFile, ModelEntry};

/// The license gates (see [`LicenseAcceptance`]) of `manifest`'s model files that are not
/// installed yet, one per check link. Empty for a Blueprint the user added: those never
/// carry one.
pub(crate) fn pending_acceptances<'a>(
    manifest: &'a ManifestFile,
    installed: &InstalledModels,
) -> Vec<&'a LicenseAcceptance> {
    let mut gates: Vec<&LicenseAcceptance> = Vec::new();
    for model in &manifest.models {
        let Some(gate) = &model.acceptance else {
            continue;
        };
        if model_is_ready(model, installed) {
            continue;
        }
        if !gates.iter().any(|g| g.check_url() == gate.check_url()) {
            gates.push(gate);
        }
    }
    gates
}

/// Check that the user has accepted each of `gates` on Hugging Face, asking `access` (the
/// token downloads use; [`crate::providers::hf_access`] outside tests) for each check
/// file. Runs before any of the Blueprint's files download, so a file from a mirror is never
/// fetched until its license was accepted on the maker's page.
///
/// # Errors
/// The first gate not accepted, or that could not be checked, in plain words with the
/// next step.
pub(crate) fn check_acceptances(
    gates: &[&LicenseAcceptance],
    access: impl Fn(&str) -> HfAccess,
) -> Result<(), String> {
    for gate in gates {
        acceptance_verdict(gate, access(&gate.check_url()))?;
    }
    Ok(())
}

/// What Hugging Face's `answer` about `gate`'s check file means for the install.
fn acceptance_verdict(gate: &LicenseAcceptance, answer: HfAccess) -> Result<(), String> {
    let repo = gate.check_repo.trim();
    let page = gate.hf_page.trim();
    match answer {
        HfAccess::Granted => Ok(()),
        HfAccess::TermsNotAccepted => Err(format!(
            "The license for {repo} hasn't been accepted on Hugging Face yet. Open {page} \
             while signed in with the account your token belongs to, accept it, then press \
             Retry."
        )),
        HfAccess::TokenRejected => Err(format!(
            "Hugging Face refused your token, so the license for {repo} couldn't be checked. \
             Save a new token in Settings, then press Retry."
        )),
        HfAccess::NoToken => Err(format!(
            "A Hugging Face token is needed to check that you've accepted the license for \
             {repo} ({page}). Add one in Settings, then press Retry."
        )),
        HfAccess::Unknown => Err(format!(
            "Couldn't check with Hugging Face that you've accepted the license for {repo}. \
             Check your connection, then press Retry."
        )),
    }
}

/// The custom nodes Blueprint `id` (from `source`, Official or Mine) installs, each
/// checked to be a pin ([`check_custom_node`]).
///
/// Only Official Blueprints may list custom nodes. A node is Python that ComfyUI runs at
/// its next start; one from a Blueprint someone shared would run their code on this PC.
///
/// # Errors
/// A user Blueprint that lists any custom node, or an Official one with an entry that is
/// not a valid pin.
pub(crate) fn checked_custom_nodes<'a>(
    id: &str,
    manifest: &'a ManifestFile,
    source: CatalogOrigin,
) -> Result<&'a [CustomNodeDep], String> {
    let nodes = manifest.custom_nodes.as_slice();
    if nodes.is_empty() {
        return Ok(nodes);
    }
    if source != CatalogOrigin::Official {
        return Err(format!(
            "Blueprint '{id}' lists ComfyUI custom nodes. Blueprints you add can't install \
             custom nodes, because they run third-party code. Install the nodes yourself, \
             then remove \"customNodes\" from its manifest.json."
        ));
    }
    for node in nodes {
        check_custom_node(node).map_err(|e| format!("Blueprint '{id}': {e}"))?;
    }
    Ok(nodes)
}

/// Check that `node` is a pin: a plain folder name, an https repo and a full commit SHA.
///
/// The name may not be one the app manages itself (Ultimate SD Upscale, the ControlNet
/// preprocessors, IP-Adapter), or start with a dot (the app's own temporary folders do).
///
/// # Errors
/// When any of the above does not hold.
pub(crate) fn check_custom_node(node: &CustomNodeDep) -> Result<(), String> {
    let name = node.name.as_str();
    if safe_path::safe_file_name(name).is_err() || name.starts_with('.') {
        return Err(format!("invalid custom node name: {name:?}"));
    }
    if MANAGED_NODES
        .iter()
        .any(|pin| pin.folder.eq_ignore_ascii_case(name))
    {
        return Err(format!(
            "custom node '{name}' is one the app installs itself"
        ));
    }
    git::check_repo_url(&node.repo).map_err(|e| format!("custom node '{name}': {e}"))?;
    if !git::is_commit_sha(&node.commit) {
        return Err(format!(
            "custom node '{name}' must pin a full 40-digit commit SHA, not {:?}",
            node.commit
        ));
    }
    Ok(())
}

/// Install `nodes` (from [`checked_custom_nodes`]) into the live ComfyUI's `custom_nodes`.
///
/// # Errors
/// See [`install_custom_nodes_in`]; also when ComfyUI is not installed.
pub(crate) fn install_custom_nodes(app: &AppHandle, nodes: &[CustomNodeDep]) -> Result<(), String> {
    if nodes.is_empty() {
        return Ok(());
    }
    let portable = comfy::live_portable_root_for_app(app).map_err(|_| {
        "ComfyUI portable not found - install the runtime before custom nodes".to_string()
    })?;
    let custom_dir = portable.join("ComfyUI").join("custom_nodes");
    fs::create_dir_all(&custom_dir).map_err(|e| e.to_string())?;
    if install_custom_nodes_in(&custom_dir, nodes)? {
        // A running ComfyUI loads them only after a restart.
        comfy::mark_nodes_changed();
    }
    Ok(())
}

/// Clone each of `nodes` into `custom_dir/<name>` at its pinned commit. Returns true when
/// anything was cloned.
///
/// A folder already at the pin is left alone. One the app installed at another pin is
/// replaced. One the app did not install (no pin marker), at any other commit, is never
/// deleted: the install stops and says to move it.
///
/// # Errors
/// A node that is not a valid pin, a folder in the way, or a failed, timed-out, paused or
/// cancelled clone.
pub(crate) fn install_custom_nodes_in(
    custom_dir: &Path,
    nodes: &[CustomNodeDep],
) -> Result<bool, String> {
    let mut cloned = false;
    for node in nodes {
        download::checkpoint()?;
        check_custom_node(node)?;
        let dest = safe_path::contained_join(custom_dir, Path::new(&node.name))?;
        if dest.exists() {
            if upscale::dir_at_commit(&dest, &node.commit) {
                continue;
            }
            if !dest.join(NODE_PIN_MARKER).is_file() {
                return Err(format!(
                    "ComfyUI/custom_nodes/{} is already there at another version. Move that \
                     folder somewhere else, then install again.",
                    node.name
                ));
            }
        }
        cloned = true;
        upscale::install_at_commit_from_git(&node.repo, &node.commit, &dest)
            .map_err(|e| format!("custom node {}: {e}", node.name))?;
    }
    Ok(cloned)
}

/// `model`'s file relative to the models folder, refused when its `path` or `filename`
/// could lead outside it (see [`safe_path::model_file`]).
pub(crate) fn model_rel_path(model: &ModelEntry) -> Result<PathBuf, String> {
    safe_path::model_file(&model.path, &model.filename)
        .map_err(|_| format!("invalid model entry: {}", model.filename))
}

/// Where `model` is written in the models library: [`model_rel_path`] joined under
/// `models_root`, also refused when a link inside the library leads outside it.
pub(crate) fn model_dest(models_root: &Path, model: &ModelEntry) -> Result<PathBuf, String> {
    safe_path::contained_join(models_root, &model_rel_path(model)?)
}

/// Whether `model` is installed: [`InstalledModels::file_ready`] for its file. An entry that
/// could point outside the library never counts as installed.
pub(crate) fn model_is_ready(model: &ModelEntry, installed: &InstalledModels) -> bool {
    model_rel_path(model).is_ok_and(|rel| installed.file_ready(&rel, &model.url))
}

pub(crate) fn validate_model_paths(model: &ModelEntry) -> Result<(), String> {
    validate_model_paths_allow_empty_url(model)?;
    if model.url.trim().is_empty() {
        return Err(format!(
            "model '{}' is missing a download url",
            model.filename
        ));
    }
    Ok(())
}

pub(crate) fn validate_model_paths_allow_empty_url(model: &ModelEntry) -> Result<(), String> {
    model_rel_path(model).map(|_| ())
}

/// Human size with 1024-based units, e.g. `1.50 GB`.
pub(crate) fn format_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let n = n as f64;
    if n >= GB {
        format!("{:.2} GB", n / GB)
    } else if n >= MB {
        format!("{:.1} MB", n / MB)
    } else if n >= KB {
        format!("{:.1} KB", n / KB)
    } else {
        format!("{n} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, filename: &str) -> ModelEntry {
        ModelEntry {
            filename: filename.into(),
            path: path.into(),
            url: "https://example.com/m.safetensors".into(),
            sha256: None,
            gated: false,
            role: "unet".into(),
            acceptance: None,
            alternatives: Vec::new(),
        }
    }

    fn gate(repo: &str) -> LicenseAcceptance {
        LicenseAcceptance {
            hf_page: format!("https://huggingface.co/{repo}"),
            check_repo: repo.into(),
            check_revision: COMMIT.into(),
            check_file: "model_index.json".into(),
        }
    }

    #[test]
    fn the_acceptance_check_asks_for_the_check_file_in_the_makers_repo() {
        let krea = gate("krea/Krea-2-Turbo");
        assert_eq!(
            krea.check_url(),
            format!("https://huggingface.co/krea/Krea-2-Turbo/resolve/{COMMIT}/model_index.json")
        );
        let asked = std::cell::RefCell::new(Vec::new());
        let ok = check_acceptances(&[&krea], |url| {
            asked.borrow_mut().push(url.to_string());
            HfAccess::Granted
        });
        assert_eq!(ok, Ok(()));
        assert_eq!(asked.into_inner(), [krea.check_url()]);
    }

    #[test]
    fn only_an_accepted_license_lets_the_install_go_on() {
        let krea = gate("krea/Krea-2-Turbo");
        let verdict = |answer| check_acceptances(&[&krea], |_| answer);
        assert_eq!(verdict(HfAccess::Granted), Ok(()));

        // 403 GatedRepo: the account hasn't accepted. The message links the page.
        let err = verdict(HfAccess::TermsNotAccepted).unwrap_err();
        assert!(err.contains("hasn't been accepted"), "{err}");
        assert!(
            err.contains("https://huggingface.co/krea/Krea-2-Turbo"),
            "{err}"
        );
        // 401: the token itself was refused.
        let err = verdict(HfAccess::TokenRejected).unwrap_err();
        assert!(err.contains("refused your token"), "{err}");
        // No token: one is needed even though the mirror itself is open.
        let err = verdict(HfAccess::NoToken).unwrap_err();
        assert!(err.contains("token is needed"), "{err}");
        // Offline or a server error: not checked, so not downloaded.
        let err = verdict(HfAccess::Unknown).unwrap_err();
        assert!(err.contains("Couldn't check"), "{err}");
    }

    #[test]
    fn every_gate_is_checked_and_the_first_refusal_stops_the_install() {
        let (a, b) = (gate("org/a"), gate("org/b"));
        let err = check_acceptances(&[&a, &b], |url| {
            if url.contains("org/b") {
                HfAccess::TermsNotAccepted
            } else {
                HfAccess::Granted
            }
        })
        .unwrap_err();
        assert!(err.contains("org/b"), "{err}");
    }

    #[test]
    fn pending_gates_are_one_per_check_link_and_never_from_a_mine_pack() {
        let root = crate::user_packs::tests::temp_root("bp-pending-gates");
        let installed = InstalledModels::empty(&root);
        let mut unet = entry("diffusion_models", "a.safetensors");
        unet.acceptance = Some(gate("org/a"));
        let mut twin = entry("diffusion_models", "b.safetensors");
        twin.acceptance = Some(gate("org/a"));
        let mut manifest: ManifestFile = serde_json::from_value(serde_json::json!({
            "id": "pack", "name": "Pack", "runtime": "comfyui",
        }))
        .unwrap();
        manifest.models = vec![unet, twin, entry("vae", "open.safetensors")];

        let pending = pending_acceptances(&manifest, &installed);
        assert_eq!(pending, [&gate("org/a")], "one check per check link");

        manifest.drop_official_only();
        assert!(pending_acceptances(&manifest, &installed).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn model_entries_must_stay_inside_the_models_folder() {
        assert!(validate_model_paths(&entry("diffusion_models", "flux.safetensors")).is_ok());
        assert!(validate_model_paths(&entry("loras/flux", "x.safetensors")).is_ok());
        for (path, filename) in [
            ("", "x.safetensors"),
            ("vae", ""),
            (
                "\\Users\\me\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu",
                "x.bat",
            ),
            ("C:vae", "x.safetensors"),
            ("vae", "C:x.safetensors"),
            ("vae", "x.safetensors:hidden"),
            ("../vae", "x.safetensors"),
            ("vae", ".."),
            ("\\\\server\\share", "x.safetensors"),
            ("/etc", "x"),
        ] {
            let model = entry(path, filename);
            assert!(
                validate_model_paths(&model).is_err(),
                "{path:?} + {filename:?}"
            );
            assert!(model_dest(Path::new("."), &model).is_err());
            assert!(!model_is_ready(
                &model,
                &InstalledModels::empty(Path::new("."))
            ));
        }
    }

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn node(name: &str) -> CustomNodeDep {
        CustomNodeDep {
            name: name.into(),
            repo: "https://github.com/example/node.git".into(),
            commit: COMMIT.into(),
        }
    }

    #[test]
    fn custom_node_names_must_be_one_plain_folder() {
        assert!(check_custom_node(&node("ComfyUI-Example")).is_ok());
        for bad in [
            "",
            "node:stream",
            "C:node",
            "a/b",
            "a\\b",
            "..",
            "node.",
            ".oga_usdu_extract",
            "comfyui_ultimatesdupscale",
        ] {
            assert!(check_custom_node(&node(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_node_already_at_its_pin_is_left_alone() {
        let root = crate::user_packs::tests::temp_root("bp-nodes-at-pin");
        let dest = root.join("node");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join(NODE_PIN_MARKER), COMMIT).unwrap();
        fs::write(dest.join("keep.py"), "mine").unwrap();

        let cloned = install_custom_nodes_in(&root, &[node("node")]).unwrap();
        assert!(!cloned, "nothing new for ComfyUI to load");
        assert_eq!(fs::read_to_string(dest.join("keep.py")).unwrap(), "mine");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_the_app_did_not_install_is_never_replaced() {
        let root = crate::user_packs::tests::temp_root("bp-nodes-theirs");
        let dest = root.join("node");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("their_work.py"), "theirs").unwrap();

        let err = install_custom_nodes_in(&root, &[node("node")]).unwrap_err();
        assert!(err.contains("already there"), "{err}");
        assert_eq!(
            fs::read_to_string(dest.join("their_work.py")).unwrap(),
            "theirs"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_bad_entry_is_refused_before_anything_is_touched() {
        let root = crate::user_packs::tests::temp_root("bp-nodes-bad");
        let mut branch = node("node");
        branch.commit = "main".into();
        assert!(install_custom_nodes_in(&root, &[branch]).is_err());
        assert!(install_custom_nodes_in(&root, &[node("node:x")]).is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&root);
    }
}
