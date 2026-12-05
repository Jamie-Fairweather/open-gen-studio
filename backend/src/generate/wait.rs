use crate::db::Job;
use crate::generate::api::{comfy_client, write_then_rename};
use crate::generate::comfy_error::{
    execution_error_log, execution_error_summary, history_error_log, history_error_summary,
};
use crate::generate::types::ComfyImageRef;
use crate::gpu_jobs::CancelToken;
use crate::ipc::{JobProgress, JobStage};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri_specta::Event;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{connect, Message, WebSocket};

/// At most one live preview frame is written to disk per this interval; the sampler can send
/// several a second, and the UI only shows the latest one.
const PREVIEW_MIN_INTERVAL: Duration = Duration::from_millis(250);
/// At most one `progress` event (a sampler step, or tokens written) goes to the UI per this
/// interval, plus the last one; the sampler and the text model can fire very fast.
const STEP_MIN_INTERVAL: Duration = Duration::from_millis(120);
/// While the socket is quiet, how often to check `/history` in case the "done" event was missed.
const WS_HISTORY_POLL: Duration = Duration::from_secs(2);
/// Poll interval when we only have `/history` (no socket).
const HISTORY_POLL: Duration = Duration::from_millis(800);

pub(crate) type ComfySocket = WebSocket<MaybeTlsStream<TcpStream>>;

pub(crate) fn connect_comfy_ws(port: u16, client_id: &str) -> Result<ComfySocket, String> {
    let url = format!("ws://127.0.0.1:{port}/ws?clientId={client_id}");
    let (mut socket, _) = connect(&url).map_err(|e| format!("Comfy /ws connect failed: {e}"))?;
    // A `ws://` URL always gives a plain TCP stream.
    if let MaybeTlsStream::Plain(stream) = socket.get_mut() {
        stream
            .set_read_timeout(Some(Duration::from_millis(400)))
            .map_err(|e| e.to_string())?;
    }
    Ok(socket)
}

/// Live latent-preview frames of running jobs (`tmp/`), wiped at launch. Gallery thumbnails
/// live elsewhere (`gallery::thumbnails_dir`).
fn live_preview_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?.join("tmp"))
}

/// Drop live latent-preview frames for one job (`{job_id}_0.*` / `{job_id}_1.*`, and any
/// half-written `.part` file).
pub fn cleanup_job_previews(app: &AppHandle, job_id: &str) {
    let Ok(dir) = live_preview_dir(app) else {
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
pub fn clear_live_previews(app: &AppHandle) {
    let Ok(dir) = live_preview_dir(app) else {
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

/// Lets one event through per interval ([`PREVIEW_MIN_INTERVAL`] for preview frames,
/// [`STEP_MIN_INTERVAL`] for progress); the rest are dropped.
struct Throttle {
    last: Option<Instant>,
    every: Duration,
}

impl Throttle {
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
    let dir = live_preview_dir(app).ok()?;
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

/// Short reason for a history entry whose status says error; the full ComfyUI payload
/// (traceback included) goes to the log only.
fn history_failure(status: &Value) -> String {
    log::error!("ComfyUI job failed: {}", history_error_log(status));
    history_error_summary(status)
}

/// What a `/history` entry's status says: an error when the prompt failed, `true` when it
/// finished, `false` while it has not (or the entry has no status yet).
fn history_status_done(entry: &Value) -> Result<bool, String> {
    let Some(status) = entry.get("status") else {
        return Ok(false);
    };
    let completed = status
        .get("completed")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let status_str = status
        .get("status_str")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if status_str.to_ascii_lowercase().contains("error") {
        return Err(history_failure(status));
    }
    Ok(completed || status_str.eq_ignore_ascii_case("success"))
}

/// What each output node of a finished text prompt showed (`PreviewAny`'s `text`), by node
/// id. A tool reads its answer and its reasoning from the nodes it wired for them, so the
/// two never mix.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextOutputs(BTreeMap<String, String>);

impl TextOutputs {
    /// The `text` every node in a history entry's `outputs` showed. ComfyUI stores it as a
    /// list (`["…"]`); its items are joined by newlines.
    pub(crate) fn from_entry(entry: &Value) -> Self {
        let mut by_node = BTreeMap::new();
        let Some(outputs) = entry.get("outputs").and_then(Value::as_object) else {
            return Self(by_node);
        };
        for (node, out) in outputs {
            let text = match out.get("text") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => continue,
            };
            by_node.insert(node.clone(), text);
        }
        Self(by_node)
    }

    /// The text node `id` showed (possibly empty); `None` when it showed none.
    pub fn node(&self, id: &str) -> Option<&str> {
        self.0.get(id).map(String::as_str)
    }
}

fn text_from_history_entry(entry: &Value) -> Result<Option<TextOutputs>, String> {
    if history_status_done(entry)? {
        return Ok(Some(TextOutputs::from_entry(entry)));
    }
    // Some builds populate outputs before status.completed flips.
    let outputs = TextOutputs::from_entry(entry);
    Ok((!outputs.0.is_empty()).then_some(outputs))
}

/// One kind of prompt a wait follows: how it reads the finished prompt's outputs from its
/// `/history` entry, and what it does with ComfyUI's live socket events on the way.
trait PromptWatch {
    /// What the finished prompt gives back.
    type Output;

    /// The outputs in the prompt's `/history` entry; `None` while it has not finished, an
    /// error when it failed.
    fn finished(&self, entry: &Value) -> Result<Option<Self::Output>, String>;

    /// A `progress` event for the prompt (`value` of `max`: sampler steps, or tokens
    /// written), at most one per [`STEP_MIN_INTERVAL`] plus the last.
    fn progress(&mut self, value: u64, max: u64);

    /// A binary socket frame; ComfyUI sends them only to the client that queued the
    /// running prompt (us).
    fn binary(&mut self, _payload: &[u8]) {}

    /// The error when ComfyUI said the prompt finished but `/history` never had it.
    fn missing(&self) -> &'static str;
}

/// An image job: sampler steps and live latent previews go to the job's screen.
struct ImageWatch<'a> {
    app: &'a AppHandle,
    job: &'a Job,
    previews: Throttle,
    preview_slot: u8,
}

impl PromptWatch for ImageWatch<'_> {
    type Output = Vec<ComfyImageRef>;

    fn finished(&self, entry: &Value) -> Result<Option<Self::Output>, String> {
        outputs_from_history_entry(entry)
    }

    fn progress(&mut self, value: u64, max: u64) {
        let message = if max > 0 {
            format!("Sampling… {value}/{max}")
        } else {
            "Sampling…".into()
        };
        let _ = JobProgress {
            step: Some(value as u32),
            max: Some(max as u32),
            ..JobProgress::new(&self.job.id, self.job.kind, JobStage::Step, message)
        }
        .emit(self.app);
    }

    fn binary(&mut self, payload: &[u8]) {
        if !self.previews.ready(Instant::now()) {
            return;
        }
        let job_id = self.job.id.as_str();
        if let Some(path) = write_preview_frame(self.app, job_id, self.preview_slot, payload) {
            self.preview_slot ^= 1;
            let _ = JobProgress {
                preview_path: Some(path.display().to_string()),
                ..JobProgress::new(job_id, self.job.kind, JobStage::Preview, "Preview")
            }
            .emit(self.app);
        }
    }

    fn missing(&self) -> &'static str {
        "Comfy finished but history had no images"
    }
}

/// A text job (Prompt Tools): each `progress` is the tokens written so far, of the most the
/// answer may take, and goes to `on_progress`.
struct TextWatch<'a> {
    on_progress: &'a mut dyn FnMut(u32, u32),
}

impl PromptWatch for TextWatch<'_> {
    type Output = TextOutputs;

    fn finished(&self, entry: &Value) -> Result<Option<Self::Output>, String> {
        text_from_history_entry(entry)
    }

    fn progress(&mut self, value: u64, max: u64) {
        let clamp = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
        (self.on_progress)(clamp(value), clamp(max));
    }

    fn missing(&self) -> &'static str {
        "Comfy finished but history had no text"
    }
}

/// Wait for a text prompt (Prompt Tools) the way [`wait_for_outputs`] waits for images: over
/// ComfyUI's socket, opened with the client id the prompt was queued with, falling back to
/// polling `/history` without one or when it drops. `on_progress` gets the tokens written
/// so far and the most the answer may take, as ComfyUI reports them. The model can stop
/// short of that most; the wait ends as soon as the prompt finishes.
///
/// Like [`wait_for_outputs`], it fails only after `idle_timeout` with no sign that ComfyUI
/// is working on the prompt; the caller takes the prompt off ComfyUI when this fails.
///
/// # Errors
/// When the prompt fails, is cancelled or interrupted, or shows no progress for
/// `idle_timeout`.
pub fn wait_for_text(
    socket: Option<ComfySocket>,
    port: u16,
    prompt_id: &str,
    idle_timeout: Duration,
    cancel: &CancelToken,
    on_progress: &mut dyn FnMut(u32, u32),
) -> Result<TextOutputs, String> {
    let idle = IdleTimer::new(idle_timeout);
    let mut watch = TextWatch { on_progress };
    match socket {
        Some(socket) => wait_via_ws(socket, port, prompt_id, idle, cancel, &mut watch),
        None => wait_via_history(port, prompt_id, idle, cancel, &watch),
    }
}

fn outputs_from_history_entry(entry: &Value) -> Result<Option<Vec<ComfyImageRef>>, String> {
    if history_status_done(entry)? {
        return Ok(Some(collect_images(entry)?));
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
    cancel: &CancelToken,
    job: &Job,
) -> Result<Vec<ComfyImageRef>, String> {
    let idle = IdleTimer::new(idle_timeout);
    let mut watch = ImageWatch {
        app,
        job,
        previews: Throttle::new(PREVIEW_MIN_INTERVAL),
        preview_slot: 0,
    };
    match socket {
        Some(socket) => wait_via_ws(socket, port, prompt_id, idle, cancel, &mut watch),
        None => wait_via_history(port, prompt_id, idle, cancel, &watch),
    }
}

/// Follow `prompt_id` on the socket until it finishes, handing its live events to `watch`,
/// then read its outputs from `/history` with `watch`. Falls back to [`wait_via_history`]
/// when the socket dies.
fn wait_via_ws<W: PromptWatch>(
    mut socket: ComfySocket,
    port: u16,
    prompt_id: &str,
    mut idle: IdleTimer,
    cancel: &CancelToken,
    watch: &mut W,
) -> Result<W::Output, String> {
    let mut last_history_poll = Instant::now();
    let mut steps = Throttle::new(STEP_MIN_INTERVAL);

    loop {
        if cancel.stop_requested() {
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
                    // The last event always goes through, so a bar can reach its end.
                    if value >= max || steps.ready(Instant::now()) {
                        watch.progress(value, max);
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
                    if cancel.stop_requested() {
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
                            if let Some(outputs) = watch.finished(&entry)? {
                                return Ok(outputs);
                            }
                        }
                        thread::sleep(Duration::from_millis(200));
                    }
                    return Err(watch.missing().into());
                }
            }
            Ok(Message::Binary(bin)) => {
                // Binary frames go only to the client that queued the running prompt (us).
                idle.touch();
                watch.binary(&bin);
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
                        match watch.finished(&entry) {
                            Ok(Some(outputs)) => {
                                let _ = socket.close(None);
                                return Ok(outputs);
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
                return wait_via_history(port, prompt_id, idle, cancel, watch)
                    .map_err(|hist| format!("Comfy /ws error: {e}; history fallback: {hist}"));
            }
        }
    }
}

/// Poll `/history` until `watch` finds the prompt's outputs there.
///
/// Without a socket the only sign of life is ComfyUI still listing the prompt as running or
/// waiting, so that is what keeps the wait going. A prompt ComfyUI lost (neither queued nor in
/// history) runs into the idle limit.
fn wait_via_history<W: PromptWatch>(
    port: u16,
    prompt_id: &str,
    mut idle: IdleTimer,
    cancel: &CancelToken,
    watch: &W,
) -> Result<W::Output, String> {
    loop {
        if cancel.stop_requested() {
            return Err("cancelled".into());
        }
        if let Some(entry) = history_entry(port, prompt_id)? {
            if let Some(outputs) = watch.finished(&entry)? {
                return Ok(outputs);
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
        let mut throttle = Throttle::new(Duration::from_millis(250));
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

    #[test]
    fn text_outputs_are_read_per_node() {
        let entry = json!({
            "outputs": {
                "5": { "text": ["A red fox in snow."] },
                "6": { "text": ["The user wants a fox."] },
                "7": { "text": "plain string" },
                "8": { "images": [{ "filename": "a.png" }] },
            },
            "status": { "completed": true, "status_str": "success" },
        });
        let outputs = TextOutputs::from_entry(&entry);
        assert_eq!(outputs.node("5"), Some("A red fox in snow."));
        assert_eq!(outputs.node("6"), Some("The user wants a fox."));
        assert_eq!(outputs.node("7"), Some("plain string"));
        // A node with no text, or no such node: nothing.
        assert_eq!(outputs.node("8"), None);
        assert_eq!(outputs.node("9"), None);
    }

    #[test]
    fn a_finished_text_prompt_keeps_an_empty_answer_for_the_tool_to_explain() {
        // Thinking used up `max_length`: slot 0 is empty. The wait hands that back so the
        // tool can say why, instead of failing with "no text".
        let entry = json!({
            "outputs": { "4": { "text": [""] }, "5": { "text": ["half a thought"] } },
            "status": { "completed": true, "status_str": "success" },
        });
        let outputs = text_from_history_entry(&entry).unwrap().unwrap();
        assert_eq!(outputs.node("4"), Some(""));
        assert_eq!(outputs.node("5"), Some("half a thought"));

        // Not finished yet, and no outputs: keep waiting.
        let running = json!({ "outputs": {}, "status": { "completed": false } });
        assert_eq!(text_from_history_entry(&running).unwrap(), None);
        // Failed: the wait stops with ComfyUI's reason.
        let failed = json!({ "status": { "completed": false, "status_str": "error" } });
        assert!(text_from_history_entry(&failed).is_err());
    }

    /// A fake ComfyUI on a local port: a socket client gets `events` (then the socket stays
    /// open until the client closes it), and any `/history/…` or `/queue` request gets
    /// `history` (the entry is filed under `prompt_id`) or an empty queue. Returns the port.
    fn fake_comfy(events: Vec<Value>, prompt_id: &'static str, history: Value) -> u16 {
        use std::io::Read;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let history = json!({ prompt_id: history }).to_string();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    return;
                };
                let mut peek = [0u8; 64];
                let n = stream.peek(&mut peek).unwrap_or(0);
                if String::from_utf8_lossy(&peek[..n]).starts_with("GET /ws") {
                    let events = events.clone();
                    thread::spawn(move || {
                        let Ok(mut ws) = tungstenite::accept(stream) else {
                            return;
                        };
                        for event in events {
                            if event.get("sleep_ms").is_some() {
                                let ms = event["sleep_ms"].as_u64().unwrap_or(0);
                                thread::sleep(Duration::from_millis(ms));
                                continue;
                            }
                            if ws.send(Message::Text(event.to_string().into())).is_err() {
                                return;
                            }
                        }
                        while ws.read().is_ok() {}
                    });
                    continue;
                }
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
                let body = if path.starts_with("/history/") {
                    history.clone()
                } else {
                    json!({ "queue_running": [], "queue_pending": [] }).to_string()
                };
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.shutdown(std::net::Shutdown::Write);
            }
        });
        port
    }

    fn progress(prompt_id: &str, value: u64, max: u64) -> Value {
        json!({ "type": "progress", "data": { "prompt_id": prompt_id, "node": "4", "value": value, "max": max } })
    }

    fn finished_text_entry() -> Value {
        json!({
            "outputs": {
                "5": { "text": ["A red fox in snow."] },
                "6": { "text": ["The user wants a fox."] },
            },
            "status": { "completed": true, "status_str": "success" },
        })
    }

    #[test]
    fn a_text_wait_forwards_token_progress_and_ends_when_the_answer_does() {
        let events = vec![
            json!({ "type": "execution_start", "data": { "prompt_id": "p1" } }),
            // Another client's prompt: not ours, never forwarded.
            progress("other", 50, 50),
            progress("p1", 1, 4096),
            // Within the throttle interval of the last one: dropped.
            progress("p1", 2, 4096),
            json!({ "sleep_ms": STEP_MIN_INTERVAL.as_millis() as u64 + 80 }),
            progress("p1", 3, 4096),
            // The model stopped far short of 4096: the prompt is done all the same.
            json!({ "type": "executing", "data": { "prompt_id": "p1", "node": null } }),
        ];
        let port = fake_comfy(events, "p1", finished_text_entry());
        let socket = connect_comfy_ws(port, "client-1").unwrap();
        let mut seen = Vec::new();
        let outputs = wait_for_text(
            Some(socket),
            port,
            "p1",
            Duration::from_secs(30),
            &CancelToken::default(),
            &mut |written, most| seen.push((written, most)),
        )
        .unwrap();
        assert_eq!(seen, vec![(1, 4096), (3, 4096)]);
        assert_eq!(outputs.node("5"), Some("A red fox in snow."));
        assert_eq!(outputs.node("6"), Some("The user wants a fox."));
    }

    #[test]
    fn a_text_wait_without_a_socket_still_finishes_from_history() {
        let port = fake_comfy(Vec::new(), "p2", finished_text_entry());
        let mut seen = Vec::new();
        let outputs = wait_for_text(
            None,
            port,
            "p2",
            Duration::from_secs(30),
            &CancelToken::default(),
            &mut |written, most| seen.push((written, most)),
        )
        .unwrap();
        assert!(seen.is_empty(), "no socket, no live progress");
        assert_eq!(outputs.node("5"), Some("A red fox in snow."));
    }

    #[test]
    fn a_text_wait_reports_comfyuis_error() {
        let events = vec![json!({
            "type": "execution_error",
            "data": {
                "prompt_id": "p3",
                "node_type": "TextGenerateV2",
                "exception_message": "CUDA out of memory",
            },
        })];
        let port = fake_comfy(events, "p3", json!({}));
        let socket = connect_comfy_ws(port, "client-3").unwrap();
        let err = wait_for_text(
            Some(socket),
            port,
            "p3",
            Duration::from_secs(30),
            &CancelToken::default(),
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(err, "ComfyUI failed in TextGenerateV2: CUDA out of memory");
    }
}
