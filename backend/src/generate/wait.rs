use crate::generate::api::{comfy_client, write_then_rename};
use crate::generate::comfy_error::{
    execution_error_log, execution_error_summary, history_error_log, history_error_summary,
};
use crate::generate::types::ComfyImageRef;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{connect, Message, WebSocket};

/// At most one live preview frame is written to disk per this interval; the sampler can send
/// several a second, and the UI only shows the latest one.
const PREVIEW_MIN_INTERVAL: Duration = Duration::from_millis(250);
/// While the socket is quiet, how often to check `/history` in case the "done" event was missed.
const WS_HISTORY_POLL: Duration = Duration::from_secs(2);
/// Poll interval when we only have `/history` (no socket).
const HISTORY_POLL: Duration = Duration::from_millis(800);

pub(crate) fn job_cancelled(cancelled: &Mutex<HashSet<String>>, job_id: &str) -> bool {
    cancelled
        .lock()
        .map(|set| set.contains(job_id))
        .unwrap_or(false)
}

pub(crate) type ComfySocket = WebSocket<MaybeTlsStream<TcpStream>>;

pub(crate) fn connect_comfy_ws(port: u16, client_id: &str) -> Result<ComfySocket, String> {
    let url = format!("ws://127.0.0.1:{port}/ws?clientId={client_id}");
    let (mut socket, _) = connect(&url).map_err(|e| format!("Comfy /ws connect failed: {e}"))?;
    match socket.get_mut() {
        MaybeTlsStream::Plain(stream) => {
            stream
                .set_read_timeout(Some(Duration::from_millis(400)))
                .map_err(|e| e.to_string())?;
        }
        _ => {}
    }
    Ok(socket)
}

fn preview_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?.join("tmp"))
}

/// Drop live latent-preview frames for one job (`{job_id}_0.*` / `{job_id}_1.*`, and any
/// half-written `.part` file).
pub fn cleanup_job_previews(app: &AppHandle, job_id: &str) {
    let Ok(dir) = preview_dir(app) else {
        return;
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let prefix = format!("{job_id}_");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.starts_with(&prefix) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Wipe leftover live latent frames (e.g. after a crash). Safe at startup.
pub fn clear_preview_dir(app: &AppHandle) {
    let Ok(dir) = preview_dir(app) else {
        return;
    };
    let _ = fs::remove_dir_all(&dir);
}

/// ComfyUI binary socket event `PREVIEW_IMAGE`: `[1][image type][image bytes]`.
const BINARY_PREVIEW_IMAGE: u32 = 1;
/// ComfyUI binary socket event `PREVIEW_IMAGE_WITH_METADATA`: `[4][json len][json][image bytes]`.
const BINARY_PREVIEW_IMAGE_WITH_METADATA: u32 = 4;

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let raw = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(raw.try_into().ok()?))
}

/// The JPEG / PNG inside a ComfyUI binary socket message, with its file extension. Anything
/// else (text progress, unencoded previews, events from custom nodes) is `None`, so it is never
/// written out as a preview.
fn preview_image(payload: &[u8]) -> Option<(&[u8], &'static str)> {
    let image = match be_u32(payload, 0)? {
        BINARY_PREVIEW_IMAGE => payload.get(8..)?,
        BINARY_PREVIEW_IMAGE_WITH_METADATA => {
            let meta_len = usize::try_from(be_u32(payload, 4)?).ok()?;
            payload.get(8usize.checked_add(meta_len)?..)?
        }
        _ => return None,
    };
    if image.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some((image, "jpg"))
    } else if image.starts_with(b"\x89PNG") {
        Some((image, "png"))
    } else {
        None
    }
}

/// Lets one preview frame through per [`PREVIEW_MIN_INTERVAL`]; the rest are dropped.
struct PreviewThrottle {
    last: Option<Instant>,
    every: Duration,
}

impl PreviewThrottle {
    fn new(every: Duration) -> Self {
        Self { last: None, every }
    }

    fn ready(&mut self, now: Instant) -> bool {
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < self.every)
        {
            return false;
        }
        self.last = Some(now);
        true
    }
}

fn write_preview_frame(app: &AppHandle, job_id: &str, slot: u8, payload: &[u8]) -> Option<PathBuf> {
    let (image, ext) = preview_image(payload)?;
    let dir = preview_dir(app).ok()?;
    let _ = fs::create_dir_all(&dir);
    // A/B paths so the UI can keep reading the previous frame while we write the next. The
    // write goes through a `.part` file and a rename, so the UI never reads half a frame.
    let path = dir.join(format!("{job_id}_{slot}.{ext}"));
    write_then_rename(&path, |file| {
        file.write_all(image).map_err(|e| e.to_string())
    })
    .ok()?;
    Some(path)
}

/// Gives up on a prompt only when ComfyUI has shown no sign of working on it for `limit`, so
/// a slow but healthy job (big model load, slow sampler) is never cut off by a fixed deadline.
struct IdleTimer {
    last: Instant,
    limit: Duration,
}

impl IdleTimer {
    fn new(limit: Duration) -> Self {
        Self {
            last: Instant::now(),
            limit,
        }
    }

    fn touch(&mut self) {
        self.last = Instant::now();
    }

    fn expired_at(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last) > self.limit
    }

    fn expired(&self) -> bool {
        self.expired_at(Instant::now())
    }

    fn error(&self) -> String {
        let minutes = self.limit.as_secs().div_ceil(60).max(1);
        format!(
            "ComfyUI showed no progress for {minutes} minute{}, so the job was stopped",
            if minutes == 1 { "" } else { "s" }
        )
    }
}

/// Socket text events that show ComfyUI is working on `prompt_id`. `status` and other
/// broadcasts go to every client, so they do not count.
fn is_prompt_activity(msg_type: &str, msg_prompt: &str, prompt_id: &str) -> bool {
    match msg_type {
        // Some builds send sampler progress without a prompt id.
        "progress" => msg_prompt.is_empty() || msg_prompt == prompt_id,
        "execution_start" | "execution_cached" | "executing" | "executed" | "progress_state"
        | "execution_success" => msg_prompt == prompt_id,
        _ => false,
    }
}

fn history_entry(port: u16, prompt_id: &str) -> Result<Option<Value>, String> {
    let url = format!("http://127.0.0.1:{port}/history/{prompt_id}");
    let res = comfy_client()?
        .get(&url)
        .timeout(Duration::from_secs(30))
        .send()
        .map_err(|e| {
            format!(
                "ComfyUI is not responding on port {port} (it may have crashed while loading a model). {e}"
            )
        })?;
    if !res.status().is_success() {
        return Ok(None);
    }
    let history: Value = res.json().map_err(|e| e.to_string())?;
    Ok(history.get(prompt_id).cloned())
}

/// True when a `/queue` body lists `prompt_id` as running or waiting. Items are
/// `[number, prompt_id, prompt, extra_data, outputs]`.
fn queue_lists_prompt(queue: &Value, prompt_id: &str) -> bool {
    ["queue_running", "queue_pending"]
        .iter()
        .filter_map(|key| queue.get(key).and_then(Value::as_array))
        .flatten()
        .any(|item| item.get(1).and_then(Value::as_str) == Some(prompt_id))
}

/// Whether ComfyUI still has `prompt_id` running or waiting (`GET /queue`).
fn prompt_in_comfy_queue(port: u16, prompt_id: &str) -> Result<bool, String> {
    let url = format!("http://127.0.0.1:{port}/queue");
    let res = comfy_client()?
        .get(&url)
        .timeout(Duration::from_secs(10))
        .send()
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Ok(false);
    }
    let queue: Value = res.json().map_err(|e| e.to_string())?;
    Ok(queue_lists_prompt(&queue, prompt_id))
}

/// Collect STRING / text outputs from a finished Comfy history entry (utility jobs).
pub fn collect_text(entry: &Value) -> Result<String, String> {
    let Some(outputs) = entry.get("outputs").and_then(|v| v.as_object()) else {
        return Err("Comfy history has no outputs".into());
    };

    // Prefer caption-like keys; skip "PROMPT" when a sibling STRING exists (JoyCaption adv).
    let tier1 = ["captions", "STRING", "string", "text", "output"];
    let tier2 = ["PROMPT", "selected analyze"];

    let mut tier1_hits: Vec<String> = Vec::new();
    let mut tier2_hits: Vec<String> = Vec::new();
    let mut fallback: Vec<String> = Vec::new();

    for (_node_id, node_out) in outputs {
        let Some(obj) = node_out.as_object() else {
            continue;
        };
        for (key, val) in obj {
            let texts = strings_from_value(val);
            if texts.is_empty() {
                continue;
            }
            if tier1.iter().any(|p| key.eq_ignore_ascii_case(p)) {
                tier1_hits.extend(texts);
            } else if tier2.iter().any(|p| key.eq_ignore_ascii_case(p)) {
                tier2_hits.extend(texts);
            } else if key.eq_ignore_ascii_case("images")
                || key.eq_ignore_ascii_case("filenames")
                || key.eq_ignore_ascii_case("folder_path")
                || key.eq_ignore_ascii_case("batch_size")
            {
                continue;
            } else {
                fallback.extend(texts);
            }
        }
    }

    let joined = if !tier1_hits.is_empty() {
        tier1_hits.join("\n")
    } else if !tier2_hits.is_empty() {
        tier2_hits.join("\n")
    } else {
        fallback.join("\n")
    };
    let trimmed = joined.trim().to_string();
    if trimmed.is_empty() {
        return Err("Comfy finished but returned no text".into());
    }
    Ok(trimmed)
}

fn strings_from_value(val: &Value) -> Vec<String> {
    match val {
        Value::String(s) => normalize_text_string(s),
        Value::Array(arr) => arr
            .iter()
            .flat_map(|v| match v {
                Value::String(s) => normalize_text_string(s),
                _ => Vec::new(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Unwrap PreviewAny / list-serialized captions (`["tags…"]`) into plain text.
fn normalize_text_string(s: &str) -> Vec<String> {
    let t = s.trim();
    if t.is_empty() {
        return Vec::new();
    }
    if t.starts_with('[') {
        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(t) {
            let parts: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(|x| x.trim().to_string()))
                .filter(|x| !x.is_empty())
                .collect();
            if !parts.is_empty() {
                return vec![parts.join("\n")];
            }
        }
    }
    vec![t.to_string()]
}

/// Short reason for a history entry whose status says error; the full ComfyUI payload
/// (traceback included) goes to the log only.
fn history_failure(status: &Value) -> String {
    log::error!("ComfyUI job failed: {}", history_error_log(status));
    history_error_summary(status)
}

fn text_from_history_entry(entry: &Value) -> Result<Option<String>, String> {
    if let Some(status) = entry.get("status") {
        let completed = status
            .get("completed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let status_str = status
            .get("status_str")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if status_str.eq_ignore_ascii_case("error")
            || status_str.to_ascii_lowercase().contains("error")
        {
            return Err(history_failure(status));
        }
        if completed || status_str.eq_ignore_ascii_case("success") {
            return Ok(Some(collect_text(entry)?));
        }
    }
    if entry.get("outputs").is_some() {
        if let Ok(text) = collect_text(entry) {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

/// Wait for a text-producing Comfy prompt (history poll; no gallery).
pub fn wait_for_text(
    port: u16,
    prompt_id: &str,
    timeout: Duration,
    cancelled: &Mutex<HashSet<String>>,
    job_id: &str,
) -> Result<String, String> {
    let started = std::time::Instant::now();
    loop {
        if job_cancelled(cancelled, job_id) {
            return Err("cancelled".into());
        }
        if started.elapsed() > timeout {
            return Err(format!("timed out waiting for Comfy prompt {prompt_id}"));
        }
        if let Some(entry) = history_entry(port, prompt_id)? {
            if let Some(text) = text_from_history_entry(&entry)? {
                return Ok(text);
            }
        }
        thread::sleep(HISTORY_POLL);
    }
}

fn outputs_from_history_entry(entry: &Value) -> Result<Option<Vec<ComfyImageRef>>, String> {
    if let Some(status) = entry.get("status") {
        let completed = status
            .get("completed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let status_str = status
            .get("status_str")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if status_str.eq_ignore_ascii_case("error")
            || status_str.to_ascii_lowercase().contains("error")
        {
            return Err(history_failure(status));
        }
        if completed || status_str.eq_ignore_ascii_case("success") {
            return Ok(Some(collect_images(entry)?));
        }
    }
    // Some builds populate outputs before status.completed flips.
    if entry.get("outputs").is_some() {
        let images = collect_images(entry)?;
        if !images.is_empty() {
            return Ok(Some(images));
        }
    }
    Ok(None)
}

/// Wait via Comfy `/ws` for progress + latent previews; fall back to `/history` poll.
/// Pass an already-open socket from before `/prompt` so previews are routed here.
///
/// There is no overall deadline: the wait fails only after `idle_timeout` with no sign that
/// ComfyUI is working on the prompt. The caller takes the prompt off ComfyUI
/// ([`super::cancel_prompt`]) when this returns an error.
pub fn wait_for_outputs(
    app: &AppHandle,
    socket: Option<ComfySocket>,
    port: u16,
    prompt_id: &str,
    idle_timeout: Duration,
    cancelled: &Mutex<HashSet<String>>,
    job_id: &str,
) -> Result<Vec<ComfyImageRef>, String> {
    let idle = IdleTimer::new(idle_timeout);
    match socket {
        Some(socket) => wait_via_ws(app, socket, port, prompt_id, idle, cancelled, job_id),
        None => wait_via_history(port, prompt_id, idle, cancelled, job_id),
    }
}

fn wait_via_ws(
    app: &AppHandle,
    mut socket: ComfySocket,
    port: u16,
    prompt_id: &str,
    mut idle: IdleTimer,
    cancelled: &Mutex<HashSet<String>>,
    job_id: &str,
) -> Result<Vec<ComfyImageRef>, String> {
    let mut last_step_emit = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(Instant::now);
    let mut last_history_poll = Instant::now();
    let mut previews = PreviewThrottle::new(PREVIEW_MIN_INTERVAL);
    let mut preview_slot: u8 = 0;

    loop {
        if job_cancelled(cancelled, job_id) {
            let _ = socket.close(None);
            return Err("cancelled".into());
        }
        if idle.expired() {
            let _ = socket.close(None);
            return Err(idle.error());
        }

        match socket.read() {
            Ok(Message::Text(text)) => {
                let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let msg_type = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
                let data = msg.get("data").cloned().unwrap_or(json!({}));
                let msg_prompt = data.get("prompt_id").and_then(|v| v.as_str()).unwrap_or("");
                if is_prompt_activity(msg_type, msg_prompt, prompt_id) {
                    idle.touch();
                }

                if msg_type == "progress" && (msg_prompt.is_empty() || msg_prompt == prompt_id) {
                    let value = data.get("value").and_then(|v| v.as_u64()).unwrap_or(0);
                    let max = data.get("max").and_then(|v| v.as_u64()).unwrap_or(0);
                    // Throttle UI emits a bit - sampler can fire very fast.
                    if last_step_emit.elapsed() >= Duration::from_millis(120) || value >= max {
                        last_step_emit = Instant::now();
                        let message = if max > 0 {
                            format!("Sampling… {value}/{max}")
                        } else {
                            "Sampling…".into()
                        };
                        let _ = app.emit(
                            "jobs://progress",
                            crate::ipc::JobProgress {
                                step: Some(value as u32),
                                max: Some(max as u32),
                                ..crate::ipc::JobProgress::new(job_id, "step", message)
                            },
                        );
                    }
                } else if msg_type == "execution_error"
                    && (msg_prompt.is_empty() || msg_prompt == prompt_id)
                {
                    let _ = socket.close(None);
                    log::error!(
                        "ComfyUI execution error for prompt {prompt_id}: {}",
                        execution_error_log(&data)
                    );
                    return Err(execution_error_summary(&data));
                } else if msg_type == "execution_interrupted" && msg_prompt == prompt_id {
                    let _ = socket.close(None);
                    // Our own cancel / pause interrupts too; report it as that, not a failure.
                    if job_cancelled(cancelled, job_id) {
                        return Err("cancelled".into());
                    }
                    return Err("ComfyUI stopped this job before it finished".into());
                } else if msg_type == "executing"
                    && msg_prompt == prompt_id
                    && data.get("node").is_some_and(|v| v.is_null())
                {
                    let _ = socket.close(None);
                    // Done - pull final outputs from history.
                    for _ in 0..40 {
                        if let Some(entry) = history_entry(port, prompt_id)? {
                            if let Some(images) = outputs_from_history_entry(&entry)? {
                                return Ok(images);
                            }
                        }
                        thread::sleep(Duration::from_millis(200));
                    }
                    return Err("Comfy finished but history had no images".into());
                }
            }
            Ok(Message::Binary(bin)) => {
                // Binary frames go only to the client that queued the running prompt (us).
                idle.touch();
                if !previews.ready(Instant::now()) {
                    continue;
                }
                if let Some(path) = write_preview_frame(app, job_id, preview_slot, &bin) {
                    preview_slot ^= 1;
                    let _ = app.emit(
                        "jobs://progress",
                        crate::ipc::JobProgress {
                            preview_path: Some(path.display().to_string()),
                            ..crate::ipc::JobProgress::new(job_id, "preview", "Preview")
                        },
                    );
                }
            }
            Ok(Message::Ping(p)) => {
                let _ = socket.send(Message::Pong(p));
            }
            Ok(Message::Close(_)) | Ok(Message::Frame(_)) => {}
            Ok(Message::Pong(_)) => {}
            Err(tungstenite::Error::Io(err))
                if err.kind() == ErrorKind::WouldBlock || err.kind() == ErrorKind::TimedOut =>
            {
                // Soft-poll history so we still finish if WS misses the done event.
                if last_history_poll.elapsed() >= WS_HISTORY_POLL {
                    last_history_poll = Instant::now();
                    if let Ok(Some(entry)) = history_entry(port, prompt_id) {
                        // A finished prompt sends no more events, so a missed error would
                        // otherwise sit here until the idle limit.
                        match outputs_from_history_entry(&entry) {
                            Ok(Some(images)) => {
                                let _ = socket.close(None);
                                return Ok(images);
                            }
                            Err(err) => {
                                let _ = socket.close(None);
                                return Err(err);
                            }
                            Ok(None) => {}
                        }
                    }
                }
            }
            Err(e) => {
                let _ = socket.close(None);
                // Fall back to history polling if the socket dies mid-job.
                return wait_via_history(port, prompt_id, idle, cancelled, job_id)
                    .map_err(|hist| format!("Comfy /ws error: {e}; history fallback: {hist}"));
            }
        }
    }
}

/// Without a socket the only sign of life is ComfyUI still listing the prompt as running or
/// waiting, so that is what keeps the wait going. A prompt ComfyUI lost (neither queued nor in
/// history) runs into the idle limit.
fn wait_via_history(
    port: u16,
    prompt_id: &str,
    mut idle: IdleTimer,
    cancelled: &Mutex<HashSet<String>>,
    job_id: &str,
) -> Result<Vec<ComfyImageRef>, String> {
    loop {
        if job_cancelled(cancelled, job_id) {
            return Err("cancelled".into());
        }
        if let Some(entry) = history_entry(port, prompt_id)? {
            if let Some(images) = outputs_from_history_entry(&entry)? {
                return Ok(images);
            }
        }
        if prompt_in_comfy_queue(port, prompt_id).unwrap_or(false) {
            idle.touch();
        }
        if idle.expired() {
            return Err(idle.error());
        }
        thread::sleep(HISTORY_POLL);
    }
}

fn collect_images(entry: &Value) -> Result<Vec<ComfyImageRef>, String> {
    let mut out = Vec::new();
    let Some(outputs) = entry.get("outputs").and_then(|v| v.as_object()) else {
        return Ok(out);
    };
    for (_node_id, node_out) in outputs {
        let Some(images) = node_out.get("images").and_then(|v| v.as_array()) else {
            continue;
        };
        for img in images {
            let filename = img
                .get("filename")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if filename.is_empty() {
                continue;
            }
            out.push(ComfyImageRef {
                filename,
                subfolder: img
                    .get("subfolder")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                image_type: img
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("output")
                    .to_string(),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binary(event: u32, rest: &[u8]) -> Vec<u8> {
        let mut out = event.to_be_bytes().to_vec();
        out.extend_from_slice(rest);
        out
    }

    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    #[test]
    fn classic_preview_frames_yield_the_image() {
        let mut jpeg = 1u32.to_be_bytes().to_vec();
        jpeg.extend_from_slice(JPEG);
        let msg = binary(BINARY_PREVIEW_IMAGE, &jpeg);
        assert_eq!(preview_image(&msg), Some((JPEG, "jpg")));

        let mut png = 2u32.to_be_bytes().to_vec();
        png.extend_from_slice(PNG);
        let msg = binary(BINARY_PREVIEW_IMAGE, &png);
        assert_eq!(preview_image(&msg), Some((PNG, "png")));
    }

    #[test]
    fn preview_frames_with_metadata_skip_the_json() {
        let meta = br#"{"node_id":"7"}"#;
        let mut rest = (meta.len() as u32).to_be_bytes().to_vec();
        rest.extend_from_slice(meta);
        rest.extend_from_slice(JPEG);
        let msg = binary(BINARY_PREVIEW_IMAGE_WITH_METADATA, &rest);
        assert_eq!(preview_image(&msg), Some((JPEG, "jpg")));
    }

    #[test]
    fn non_image_binary_messages_are_ignored() {
        // Text progress (event 3) long enough to look like an image frame to the old code.
        let msg = binary(3, b"\x00\x00\x00\x017some text");
        assert_eq!(preview_image(&msg), None);
        // A preview event whose bytes are not JPEG / PNG (the old code saved these as `.bin`).
        let msg = binary(BINARY_PREVIEW_IMAGE, b"\x00\x00\x00\x01raw pixels");
        assert_eq!(preview_image(&msg), None);
        // Truncated frames, and a metadata length past the end.
        assert_eq!(preview_image(&[0, 0]), None);
        let msg = binary(BINARY_PREVIEW_IMAGE_WITH_METADATA, &u32::MAX.to_be_bytes());
        assert_eq!(preview_image(&msg), None);
    }

    #[test]
    fn preview_throttle_lets_one_frame_through_per_interval() {
        let mut throttle = PreviewThrottle::new(Duration::from_millis(250));
        let t0 = Instant::now();
        assert!(throttle.ready(t0));
        assert!(!throttle.ready(t0 + Duration::from_millis(100)));
        assert!(!throttle.ready(t0 + Duration::from_millis(249)));
        assert!(throttle.ready(t0 + Duration::from_millis(250)));
        assert!(!throttle.ready(t0 + Duration::from_millis(300)));
    }

    #[test]
    fn idle_timer_runs_from_the_last_sign_of_life() {
        let mut idle = IdleTimer::new(Duration::from_secs(600));
        let start = idle.last;
        assert!(!idle.expired_at(start + Duration::from_secs(600)));
        assert!(idle.expired_at(start + Duration::from_secs(601)));
        // A slow job that keeps reporting progress never hits the limit.
        idle.touch();
        assert!(!idle.expired_at(idle.last + Duration::from_secs(599)));
        assert!(idle.error().contains("no progress for 10 minutes"));
        assert!(IdleTimer::new(Duration::from_secs(30))
            .error()
            .contains("1 minute,"));
    }

    #[test]
    fn only_events_for_our_prompt_count_as_activity() {
        assert!(is_prompt_activity("progress", "p1", "p1"));
        assert!(is_prompt_activity("progress", "", "p1"));
        assert!(is_prompt_activity("executing", "p1", "p1"));
        assert!(is_prompt_activity("execution_cached", "p1", "p1"));
        assert!(!is_prompt_activity("executing", "other", "p1"));
        assert!(!is_prompt_activity("progress", "other", "p1"));
        // Broadcasts every client gets (queue size, custom-node monitors) are not progress.
        assert!(!is_prompt_activity("status", "", "p1"));
        assert!(!is_prompt_activity("crystools.monitor", "", "p1"));
    }

    #[test]
    fn queue_lists_running_and_waiting_prompts() {
        let queue = json!({
            "queue_running": [[3, "running-id", {}, {}, []]],
            "queue_pending": [[4, "waiting-id", {}, {}, []]],
        });
        assert!(queue_lists_prompt(&queue, "running-id"));
        assert!(queue_lists_prompt(&queue, "waiting-id"));
        assert!(!queue_lists_prompt(&queue, "lost-id"));
        assert!(!queue_lists_prompt(&json!({}), "running-id"));
    }
}
