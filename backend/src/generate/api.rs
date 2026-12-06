use crate::generate::comfy_error::prompt_rejection_summary;
use crate::generate::types::ComfyImageRef;
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// One HTTP client for every call to our local ComfyUI. A blocking reqwest client owns a
/// runtime thread and a connection pool, so building one per request (every `/history` poll)
/// wasted both. Each request sets its own timeout.
pub(crate) fn comfy_client() -> Result<&'static Client, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::http_client::blocking_builder()
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| format!("could not create the ComfyUI HTTP client: {e}"))
}

pub fn queue_prompt(port: u16, workflow: &Value, client_id: &str) -> Result<String, String> {
    let body = json!({
        "prompt": workflow,
        "client_id": client_id,
    });
    let url = format!("http://127.0.0.1:{port}/prompt");
    let res = comfy_client()?
        .post(&url)
        .timeout(Duration::from_secs(120))
        .json(&body)
        .send()
        .map_err(|e| e.to_string())?;
    let status = res.status();
    let text = res.text().map_err(|e| e.to_string())?;
    // The raw reply (node_errors, every installed model name) goes to the log only.
    if !status.is_success() {
        log::error!("ComfyUI /prompt refused the job ({status}): {text}");
        return Err(prompt_rejection_summary(status.as_u16(), &text));
    }
    let parsed: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if parsed.get("error").is_some() {
        log::error!("ComfyUI /prompt refused the job: {text}");
        return Err(prompt_rejection_summary(status.as_u16(), &text));
    }
    parsed
        .get("prompt_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("Comfy /prompt response missing prompt_id: {text}"))
}

/// Every node type (`class_type`) an API-format graph uses, sorted, each once.
pub fn workflow_node_types(workflow: &Value) -> Vec<&str> {
    let mut types: Vec<&str> = workflow
        .as_object()
        .into_iter()
        .flat_map(|nodes| nodes.values())
        .filter_map(|node| node.get("class_type")?.as_str())
        .collect();
    types.sort_unstable();
    types.dedup();
    types
}

/// The node types `workflow` uses that the ComfyUI on `port` has not loaded, asked one type
/// at a time through `GET /object_info/<type>` (ComfyUI answers `{}` for one it lacks).
///
/// # Errors
/// ComfyUI could not be asked, or gave an answer that is not JSON.
pub fn missing_node_types(port: u16, workflow: &Value) -> Result<Vec<String>, String> {
    let client = comfy_client()?;
    let mut missing = Vec::new();
    for class_type in workflow_node_types(workflow) {
        let mut url = url::Url::parse(&format!("http://127.0.0.1:{port}/object_info"))
            .map_err(|e| e.to_string())?;
        // As a path segment, so a name with spaces or slashes is escaped.
        url.path_segments_mut()
            .map_err(|()| "invalid ComfyUI URL".to_string())?
            .push(class_type);
        let res = client
            .get(url)
            .timeout(Duration::from_secs(10))
            .send()
            .map_err(|e| format!("could not ask ComfyUI which nodes it has: {e}"))?;
        if !res.status().is_success() {
            return Err(format!("Comfy /object_info failed: HTTP {}", res.status()));
        }
        let info: Value = res
            .json()
            .map_err(|e| format!("Comfy /object_info gave an unreadable answer: {e}"))?;
        if info.get(class_type).is_none() {
            missing.push(class_type.to_string());
        }
    }
    Ok(missing)
}

/// The error for a graph whose node types ComfyUI has not loaded. Names each one, with the
/// app-managed pack it comes from when there is one.
pub fn missing_nodes_error(missing: &[String]) -> String {
    let list = missing
        .iter()
        .map(|class_type| {
            match crate::pins::pin_id_for_class(class_type).and_then(crate::pins::node_pin) {
                Some(pin) => format!("{class_type} ({})", pin.label),
                None => class_type.clone(),
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "ComfyUI has not loaded these nodes: {list}. The custom node they come from is \
         missing or failed to load when ComfyUI started; the ComfyUI log says why. Install it \
         again, then try once more."
    )
}

/// Fail before submitting `workflow` when the ComfyUI on `port` lacks one of its node types,
/// so the user gets a clear error instead of ComfyUI's rejection of the whole graph.
///
/// # Errors
/// [`missing_nodes_error`] for the missing types, or why ComfyUI could not be asked.
pub fn check_nodes_loaded(port: u16, workflow: &Value) -> Result<(), String> {
    let missing = missing_node_types(port, workflow)?;
    if missing.is_empty() {
        return Ok(());
    }
    log::error!("ComfyUI lacks node types {missing:?}");
    Err(missing_nodes_error(&missing))
}

/// Stop whatever ComfyUI is running right now (`POST /interrupt` with no prompt id).
pub fn interrupt(port: u16) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{port}/interrupt");
    let res = comfy_client()?
        .post(&url)
        .timeout(Duration::from_secs(10))
        .send()
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("Comfy /interrupt failed: HTTP {}", res.status()));
    }
    Ok(())
}

/// Take one prompt off ComfyUI after we gave up on it: drop it from the waiting queue, then
/// stop it if it is the one running. Without this a timed-out or failed job keeps the GPU, the
/// next job sits at 0%, and its images pile up in `ComfyUI/output`.
///
/// Delete comes first: interrupting first could let a still-waiting prompt start in between.
/// `/interrupt` with a `prompt_id` only stops that prompt, so another job is never hit.
pub fn cancel_prompt(port: u16, prompt_id: &str) -> Result<(), String> {
    let client = comfy_client()?;
    let deleted = client
        .post(format!("http://127.0.0.1:{port}/queue"))
        .timeout(Duration::from_secs(10))
        .json(&json!({ "delete": [prompt_id] }))
        .send()
        .map_err(|e| format!("Comfy /queue delete failed: {e}"))
        .and_then(|res| {
            if res.status().is_success() {
                Ok(())
            } else {
                Err(format!("Comfy /queue delete failed: HTTP {}", res.status()))
            }
        });
    let interrupted = client
        .post(format!("http://127.0.0.1:{port}/interrupt"))
        .timeout(Duration::from_secs(10))
        .json(&json!({ "prompt_id": prompt_id }))
        .send()
        .map_err(|e| format!("Comfy /interrupt failed: {e}"))
        .and_then(|res| {
            if res.status().is_success() {
                Ok(())
            } else {
                Err(format!("Comfy /interrupt failed: HTTP {}", res.status()))
            }
        });
    deleted.and(interrupted)
}

/// Ask ComfyUI to unload models and free VRAM (`POST /free`). ComfyUI answers with an empty
/// body, so only the status is checked.
///
/// Every call resets the record of what is on the card ([`crate::gpu_jobs::vram`]), even one
/// that fails: afterwards nobody knows what is loaded, so the next job frees first.
pub fn free_vram(port: u16) -> Result<(), String> {
    crate::gpu_jobs::vram::forget();
    let url = format!("http://127.0.0.1:{port}/free");
    let res = comfy_client()?
        .post(&url)
        .timeout(Duration::from_secs(60))
        .json(&json!({
            "unload_models": true,
            "free_memory": true,
        }))
        .send()
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("Comfy /free failed: HTTP {}", res.status()));
    }
    Ok(())
}

/// Ask ComfyUI's `/view` for one output, failing on an error status.
fn open_view(port: u16, image: &ComfyImageRef) -> Result<reqwest::blocking::Response, String> {
    let url = format!(
        "http://127.0.0.1:{port}/view?filename={}&subfolder={}&type={}",
        urlencoding_filename(&image.filename),
        urlencoding_filename(&image.subfolder),
        urlencoding_filename(&image.image_type),
    );
    let res = comfy_client()?
        .get(&url)
        .timeout(Duration::from_secs(120))
        .send()
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!(
            "Comfy /view failed for {}: HTTP {}",
            image.filename,
            res.status()
        ));
    }
    Ok(res)
}

/// Fail when `/view` sent `written` bytes of `image` but promised `expected`, or sent none.
fn check_view_length(
    image: &ComfyImageRef,
    written: u64,
    expected: Option<u64>,
) -> Result<(), String> {
    if let Some(expected) = expected {
        if written != expected {
            return Err(format!(
                "Comfy /view for {} stopped early ({written} of {expected} bytes)",
                image.filename
            ));
        }
    }
    if written == 0 {
        return Err(format!(
            "Comfy /view returned an empty file for {}",
            image.filename
        ));
    }
    Ok(())
}

/// Download one output through `/view` into `dest`. The bytes go to a `.part` file first and
/// are renamed into place only when complete, so a dropped connection never leaves a truncated
/// image under the final name.
pub fn download_view(port: u16, image: &ComfyImageRef, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut res = open_view(port, image)?;
    let expected = res.content_length();
    write_then_rename(dest, |file| {
        let written = std::io::copy(&mut res, file).map_err(|e| e.to_string())?;
        check_view_length(image, written, expected)?;
        // This is the gallery copy we keep after deleting Comfy's: make it durable.
        file.sync_all().map_err(|e| e.to_string())
    })
}

/// Read one output through `/view` into memory, for a check that runs before anything is
/// written to the gallery.
pub(crate) fn fetch_view(port: u16, image: &ComfyImageRef) -> Result<Vec<u8>, String> {
    let mut res = open_view(port, image)?;
    let expected = res.content_length();
    let mut bytes = Vec::with_capacity(expected.unwrap_or(0).min(64 << 20) as usize);
    std::io::Read::read_to_end(&mut res, &mut bytes).map_err(|e| e.to_string())?;
    check_view_length(image, bytes.len() as u64, expected)?;
    Ok(bytes)
}

/// Write `bytes` (an output read with [`fetch_view`]) to `dest` the same durable way
/// [`download_view`] does.
pub(crate) fn write_view(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    write_then_rename(dest, |file| {
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())
    })
}

/// `name.png` → `name.png.part` beside it.
fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// Write `dest` through a `.part` file: `fill` writes the bytes, and only when it succeeds and
/// the data is flushed is the file renamed to `dest`. On any failure the `.part` file is removed
/// and `dest` is left untouched.
pub(crate) fn write_then_rename(
    dest: &Path,
    fill: impl FnOnce(&mut fs::File) -> Result<(), String>,
) -> Result<(), String> {
    let part = part_path(dest);
    let result = (|| {
        let mut file = fs::File::create(&part).map_err(|e| e.to_string())?;
        fill(&mut file)?;
        file.flush().map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(&part, dest).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn urlencoding_filename(s: &str) -> String {
    // Minimal encode for query values (Comfy filenames are usually safe).
    s.replace(' ', "%20")
        .replace('&', "%26")
        .replace('?', "%3F")
        .replace('#', "%23")
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ogs-api-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A local ComfyUI stand-in that knows only `known` node types. Answers `connections`
    /// requests, then stops. Returns its port.
    fn fake_object_info(known: &'static [&'static str], connections: usize) -> u16 {
        use std::io::Read;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for _ in 0..connections {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let request = String::from_utf8_lossy(&request);
                let path = request.split_whitespace().nth(1).unwrap_or("");
                let asked = path.trim_start_matches("/object_info/").replace("%20", " ");
                let body = if known.contains(&asked.as_str()) {
                    let mut info = serde_json::Map::new();
                    info.insert(asked.clone(), json!({ "name": asked }));
                    Value::Object(info).to_string()
                } else {
                    "{}".to_string()
                };
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.shutdown(std::net::Shutdown::Write);
                let _ = stream.read(&mut buf);
            }
        });
        port
    }

    #[test]
    fn a_graph_lists_each_node_type_once() {
        let workflow = json!({
            "1": { "class_type": "KSampler", "inputs": {} },
            "2": { "class_type": "CLIPTextEncode", "inputs": {} },
            "3": { "class_type": "CLIPTextEncode", "inputs": {} },
            "4": { "inputs": {} },
        });
        assert_eq!(
            workflow_node_types(&workflow),
            vec!["CLIPTextEncode", "KSampler"]
        );
        assert!(workflow_node_types(&json!([])).is_empty());
    }

    #[test]
    fn node_types_comfyui_lacks_are_found_before_submit() {
        let workflow = json!({
            "1": { "class_type": "KSampler", "inputs": {} },
            "2": { "class_type": "UltimateSDUpscale", "inputs": {} },
            "3": { "class_type": "Image Blend", "inputs": {} },
        });
        let port = fake_object_info(&["KSampler", "Image Blend"], 3);
        assert_eq!(
            missing_node_types(port, &workflow).unwrap(),
            vec!["UltimateSDUpscale".to_string()]
        );

        let port = fake_object_info(&["KSampler", "UltimateSDUpscale", "Image Blend"], 3);
        assert_eq!(check_nodes_loaded(port, &workflow), Ok(()));
    }

    #[test]
    fn the_missing_nodes_error_names_the_pack_they_come_from() {
        let err = missing_nodes_error(&["UltimateSDUpscale".into(), "Foo".into()]);
        assert!(
            err.starts_with(
                "ComfyUI has not loaded these nodes: UltimateSDUpscale (Ultimate SD Upscale), Foo."
            ),
            "{err}"
        );
        assert!(err.contains("ComfyUI log"));
    }

    #[test]
    fn a_finished_download_lands_under_the_final_name_only() {
        let dir = temp_dir();
        let dest = dir.join("krea2_00001_.png");
        write_then_rename(&dest, |f| f.write_all(b"png").map_err(|e| e.to_string())).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"png");
        assert!(!part_path(&dest).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_download_leaves_no_file_behind() {
        let dir = temp_dir();
        let dest = dir.join("krea2_00001_.png");
        let err = write_then_rename(&dest, |f| {
            f.write_all(b"half").map_err(|e| e.to_string())?;
            Err("connection dropped".into())
        })
        .unwrap_err();
        assert_eq!(err, "connection dropped");
        assert!(!dest.exists());
        assert!(!part_path(&dest).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_part_file_sits_beside_the_image() {
        let dest = Path::new("gallery").join("2026-12-04").join("x_00001_.png");
        assert_eq!(
            part_path(&dest),
            Path::new("gallery")
                .join("2026-12-04")
                .join("x_00001_.png.part")
        );
    }
}
