//! The turn driver against a throwaway DB, fake jobs and a fake model.
//!
//! [`Fake`] is the app: a real library DB and folder, the tools' install from
//! [`FakeHost`], and queue calls that insert real job rows (as the queue does) without
//! running them. A test plays the GPU worker: it ends a job by sending its
//! [`ChatJobEnded`], after adding the gallery rows a real run would save.

use super::driver::{
    open_turn_jobs, Driver, DriverHost, CHAT_JOB_LABEL, DELETE_WHILE_RUNNING, PICK_WHILE_RUNNING,
};
use super::history::History;
use super::machine::uninstalled_line;
use super::parts::{parse_parts, ChatPart, InstallModelPart, ReplyPart, ToolResultPart};
use super::start::{self, ChatImageInput, ChatPictureRef, ChatTurnStarted, SendRequest, BUSY};
use crate::blueprints::Blueprint;
use crate::chat::agent::context::CURRENT_PICTURE_SIDE;
use crate::chat::agent::conversation::{PicturePart, Turn, UserPart};
use crate::chat::agent::parse::parse_reply;
use crate::chat::choice::missing::{ModelKind, ModelPurpose};
use crate::chat::events::{ChatJobEnded, ChatJobEnding};
use crate::chat::job::ChatLlmParams;
use crate::chat::store;
use crate::chat::tools::host::{BlueprintSize, ToolHost};
use crate::chat::tools::tests::FakeHost;
use crate::chat::tools::{GenerateSpec, JobSpec};
use crate::db::job_tests::{shared_db_with, SharedTempDb};
use crate::db::{
    AssetRole, ChatAsset, ChatMessage, ChatRole, ChatStatus, Db, Job, JobKind, JobStatus,
};
use crate::image_bytes::tests::encoded;
use crate::ipc::ChatJobRef;
use crate::prompt_tools::PromptToolsModelId;
use crate::upscale::{UpscaleModelInfo, UpscaleRequest, DEFAULT_UPSCALE_ID};
use image::ImageFormat;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::MutexGuard;

/// The app, faked around a real library.
struct Fake {
    /// The library: its DB and folder.
    lib: SharedTempDb,
    /// What is installed, for the tools.
    install: FakeHost,
    /// The chat model is installed.
    model_ready: bool,
    /// Every tool job queued: its id and spec.
    tool_jobs: RefCell<Vec<(String, JobSpec)>>,
    /// For each tool job queued, whether its message already listed a mask then.
    mask_listed_at_queue: RefCell<Vec<bool>>,
    /// Every job cancelled.
    cancelled: RefCell<Vec<String>>,
    /// Every message the screens were told about, in order.
    updates: RefCell<Vec<ChatMessage>>,
    /// A library move holds the gate.
    relocating: Cell<bool>,
}

impl Fake {
    fn new() -> Self {
        Self {
            lib: shared_db_with(&[]).0,
            install: FakeHost::default(),
            model_ready: true,
            tool_jobs: RefCell::new(Vec::new()),
            mask_listed_at_queue: RefCell::new(Vec::new()),
            cancelled: RefCell::new(Vec::new()),
            updates: RefCell::new(Vec::new()),
            relocating: Cell::new(false),
        }
    }

    /// Job `id`'s status.
    fn status(&self, id: &str) -> JobStatus {
        self.db().get_job(id).unwrap().unwrap().status
    }

    /// The jobs of message `id`'s turn that are still waiting, running or paused.
    fn open_jobs(&self, id: &str) -> Vec<String> {
        open_turn_jobs(&self.db(), id)
            .unwrap()
            .into_iter()
            .map(|job| job.id)
            .collect()
    }

    /// Move job `id` the way the GPU worker would before sending `ending`.
    fn play(&self, id: &str, ending: &ChatJobEnding) {
        let to = match ending {
            ChatJobEnding::Reply(_)
            | ChatJobEnding::BadReply(_)
            | ChatJobEnding::Completed { .. } => JobStatus::Completed,
            ChatJobEnding::Failed(_) => JobStatus::Failed,
            ChatJobEnding::Paused => JobStatus::Paused,
            ChatJobEnding::Cancelled => JobStatus::Cancelled,
        };
        let db = self.db();
        let Ok(Some(job)) = db.get_job(id) else {
            return;
        };
        let mut path = Vec::new();
        if to != JobStatus::Cancelled {
            // A paused job is resumed, then runs again.
            if job.status == JobStatus::Paused {
                path.push(JobStatus::Queued);
            }
            if matches!(job.status, JobStatus::Queued | JobStatus::Paused) {
                path.push(JobStatus::Running);
            }
        }
        path.push(to);
        for to in path {
            let _ = db.transition_job(id, to, None);
        }
    }

    fn db(&self) -> MutexGuard<'_, Db> {
        self.lib.db.lock().unwrap()
    }

    fn library(&self) -> PathBuf {
        self.lib.dir().to_path_buf()
    }

    /// A new thread on `blueprint`.
    fn thread(&self, blueprint: Option<&str>) -> String {
        store::create_thread(&self.db(), blueprint.map(str::to_string))
            .unwrap()
            .id
    }

    /// A PNG at `rel` under the library.
    fn png(&self, rel: &str) -> PathBuf {
        let path = rel.split('/').fold(self.library(), |p, c| p.join(c));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, encoded(ImageFormat::Png, 8, 6)).unwrap();
        path
    }

    /// A Gallery picture at `rel`, saved by job `job_id`, with `metadata`.
    fn gallery(&self, job_id: Option<&str>, rel: &str, metadata: Value) -> String {
        let path = self.png(rel);
        self.db()
            .add_gallery_item(job_id, &path.to_string_lossy(), None, &metadata.to_string())
            .unwrap()
            .id
    }

    /// Queue tool job(s) of `kind` for `spec`, first in line, as the chat queue does.
    fn queue(
        &self,
        chat: &ChatJobRef,
        kind: JobKind,
        spec: JobSpec,
        n: usize,
    ) -> Result<Vec<String>, String> {
        if let Some(err) = &self.install.refuse {
            return Err(err.clone());
        }
        let db = self.db();
        let mask_listed = db
            .list_chat_assets(&chat.message_id)
            .unwrap()
            .iter()
            .any(|a| a.role == AssetRole::Mask);
        let params = vec!["{}"; n];
        let ids: Vec<String> = db
            .create_jobs_next(kind, &params)?
            .into_iter()
            .map(|job| job.id)
            .collect();
        for id in &ids {
            self.tool_jobs.borrow_mut().push((id.clone(), spec.clone()));
            self.mask_listed_at_queue.borrow_mut().push(mask_listed);
        }
        Ok(ids)
    }

    /// The tool jobs queued so far.
    fn tool_specs(&self) -> Vec<JobSpec> {
        self.tool_jobs
            .borrow()
            .iter()
            .map(|(_, s)| s.clone())
            .collect()
    }

    /// The last tool job queued.
    fn last_tool_job(&self) -> String {
        self.tool_jobs
            .borrow()
            .last()
            .expect("a tool job")
            .0
            .clone()
    }

    /// Message `id` as stored.
    fn message(&self, id: &str) -> ChatMessage {
        self.db().get_chat_message(id).unwrap().unwrap()
    }

    /// Message `id`'s parts.
    fn parts(&self, id: &str) -> Vec<ChatPart> {
        parse_parts(&self.message(id).parts_json)
    }

    /// Message `id`'s assets.
    fn assets(&self, id: &str) -> Vec<ChatAsset> {
        self.db().list_chat_assets(id).unwrap()
    }

    /// The jobs message `id`'s turn listed, in order.
    fn turn_jobs(&self, id: &str) -> Vec<Job> {
        let db = self.db();
        db.list_chat_turn_jobs(id)
            .unwrap()
            .into_iter()
            .filter_map(|j| db.get_job(j.job_id.as_deref()?).unwrap())
            .collect()
    }

    /// The newest chat model job of message `id`, with its params.
    fn model_job(&self, id: &str) -> (String, ChatLlmParams) {
        let job = self
            .turn_jobs(id)
            .into_iter()
            .rfind(|job| job.kind == JobKind::Chat)
            .expect("a chat model job");
        let params = ChatLlmParams::parse(&job.params_json).unwrap();
        (job.id, params)
    }
}

/// The tools' view of [`Fake`] for one turn.
struct FakeTools<'a> {
    fake: &'a Fake,
    chat: ChatJobRef,
}

impl ToolHost for FakeTools<'_> {
    fn blueprints(&self) -> Result<Vec<Blueprint>, String> {
        self.fake.install.blueprints()
    }

    fn blueprint_size(&self, id: &str) -> Result<BlueprintSize, String> {
        self.fake.install.blueprint_size(id)
    }

    fn vram_gb(&self) -> Option<f64> {
        self.fake.install.vram_gb()
    }

    fn upscalers(&self) -> Result<Vec<UpscaleModelInfo>, String> {
        self.fake.install.upscalers()
    }

    fn segmentation_ready(&self) -> Result<bool, String> {
        self.fake.install.segmentation_ready()
    }

    fn gallery_path(&self, id: &str) -> Result<String, String> {
        self.fake
            .db()
            .get_gallery_item(id)?
            .map(|item| item.path)
            .ok_or_else(|| "That picture is no longer in your Gallery.".into())
    }

    fn queue_generate(&self, spec: &GenerateSpec) -> Result<Vec<String>, String> {
        let n = spec.count as usize;
        self.fake.queue(
            &self.chat,
            JobKind::Generate,
            JobSpec::Generate(spec.clone()),
            n,
        )
    }

    fn queue_select_mask(&self, image_path: &str, area: &str) -> Result<String, String> {
        let spec = JobSpec::SelectMask {
            image_path: image_path.into(),
            area: area.into(),
        };
        Ok(self
            .fake
            .queue(&self.chat, JobKind::SelectMask, spec, 1)?
            .remove(0))
    }

    fn queue_upscale(&self, source_id: &str, request: &UpscaleRequest) -> Result<String, String> {
        let spec = JobSpec::Upscale {
            source_id: source_id.into(),
            request: request.clone(),
        };
        Ok(self
            .fake
            .queue(&self.chat, JobKind::Upscale, spec, 1)?
            .remove(0))
    }

    fn queue_remove_background(&self, source_id: &str) -> Result<String, String> {
        let spec = JobSpec::RemoveBackground {
            source_id: source_id.into(),
        };
        let kind = JobKind::RemoveBackground;
        Ok(self.fake.queue(&self.chat, kind, spec, 1)?.remove(0))
    }
}

impl DriverHost for Fake {
    type Tools<'a> = FakeTools<'a>;

    fn db(&self) -> &std::sync::Mutex<Db> {
        &self.lib.db
    }

    fn library(&self) -> Result<PathBuf, String> {
        Ok(self.library())
    }

    fn tools<'a>(&'a self, chat: &ChatJobRef, _: Option<&str>) -> FakeTools<'a> {
        FakeTools {
            fake: self,
            chat: chat.clone(),
        }
    }

    fn chat_model(&self) -> Result<PromptToolsModelId, String> {
        if self.model_ready {
            Ok(PromptToolsModelId::Qwen9B)
        } else {
            Err("No Prompt Tools model is installed.".into())
        }
    }

    fn chat_model_ready(&self, _: PromptToolsModelId) -> bool {
        self.model_ready
    }

    fn enqueue_next(&self, kind: JobKind, params_json: &str, label: &str) -> Result<Job, String> {
        assert_eq!(label, CHAT_JOB_LABEL);
        Ok(self.db().create_jobs_next(kind, &[params_json])?.remove(0))
    }

    fn cancel_job(&self, job_id: &str) {
        self.cancelled.borrow_mut().push(job_id.into());
        // As the queue does: a waiting or paused job is cancelled at once; the running one
        // is only asked to stop.
        let db = self.db();
        if let Ok(Some(job)) = db.get_job(job_id) {
            if matches!(job.status, JobStatus::Queued | JobStatus::Paused) {
                let _ = db.transition_job(job_id, JobStatus::Cancelled, None);
            }
        }
    }

    fn message_updated(&self, message: &ChatMessage) {
        self.updates.borrow_mut().push(message.clone());
    }

    fn relocating(&self) -> bool {
        self.relocating.get()
    }
}

/// Send `text` in `thread`.
fn send(driver: &mut Driver, fake: &Fake, thread: &str, text: &str) -> ChatTurnStarted {
    let req = SendRequest {
        thread_id: Some(thread.into()),
        text: text.into(),
        ..SendRequest::default()
    };
    start::send_message(driver, fake, req).unwrap()
}

/// The chat ref of `started`'s reply.
fn chat_of(started: &ChatTurnStarted) -> ChatJobRef {
    ChatJobRef {
        thread_id: started.thread_id.clone(),
        message_id: started.message_id.clone(),
    }
}

/// End job `job_id` of `started`'s turn as `ending`.
fn end_job(
    driver: &mut Driver,
    fake: &Fake,
    started: &ChatTurnStarted,
    job_id: &str,
    kind: JobKind,
    ending: ChatJobEnding,
) {
    fake.play(job_id, &ending);
    let event = ChatJobEnded {
        job_id: job_id.into(),
        kind,
        chat: chat_of(started),
        ending,
    };
    driver.job_ended(fake, event);
}

/// The model answers `started`'s waiting model call with `answer`.
fn answer(driver: &mut Driver, fake: &Fake, started: &ChatTurnStarted, answer: &str) {
    let (job_id, params) = fake.model_job(&started.message_id);
    let reply = parse_reply(answer, "", params.thinking).unwrap();
    end_job(
        driver,
        fake,
        started,
        &job_id,
        JobKind::Chat,
        ChatJobEnding::Reply(reply),
    );
}

/// A tool job finished.
fn completed(mask_path: Option<String>) -> ChatJobEnding {
    ChatJobEnding::Completed {
        mask_path,
        message: "Done".into(),
    }
}

/// A model answer: `text`, then a call to `tool` with `args`.
fn call(text: &str, tool: &str, args: &[(&str, &str)]) -> String {
    let mut out = format!("{text}\n\n<tool_call>\n<function={tool}>\n");
    for (key, value) in args {
        out.push_str(&format!("<parameter={key}>\n{value}\n</parameter>\n"));
    }
    out.push_str("</function>\n</tool_call>");
    out
}

/// The tool results in `parts`.
fn results(parts: &[ChatPart]) -> Vec<&ToolResultPart> {
    parts
        .iter()
        .filter_map(|part| match part {
            ChatPart::ToolResult(result) => Some(result),
            _ => None,
        })
        .collect()
}

/// `result`'s response as JSON.
fn response(result: &ToolResultPart) -> Value {
    serde_json::from_str(&result.response).unwrap()
}

// ---------------------------------------------------------------------------------------
// Results
// ---------------------------------------------------------------------------------------

#[test]
fn a_finished_job_becomes_output_assets_and_a_tool_response_with_its_handle() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox in the snow");

    // The message is written, the thread named and its head on the new reply.
    let user = fake.message(&started.user_message_id);
    assert_eq!(
        (user.role, user.content.as_str()),
        (ChatRole::User, "Make a fox in the snow")
    );
    let saved = fake.db().get_chat_thread(&thread).unwrap().unwrap();
    assert_eq!(saved.title, "Make a fox in the snow");
    assert_eq!(
        saved.head_message_id.as_deref(),
        Some(started.message_id.as_str())
    );
    assert!(driver.is_running(&thread));
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Running
    );

    // The model call reads the conversation, thinks (decision 7) and runs on the chat model.
    let (_, params) = fake.model_job(&started.message_id);
    assert!(params.thinking);
    assert_eq!(params.max_length, 4096);
    assert_eq!(params.model, PromptToolsModelId::Qwen9B);
    assert_eq!(params.chat, chat_of(&started));
    assert!(params.conversation.system.contains("z-image-turbo"));
    assert_eq!(params.conversation.tools.len(), 5);
    match params.conversation.turns.last() {
        Some(Turn::User(parts)) => {
            assert_eq!(parts, &[UserPart::Text("Make a fox in the snow".into())]);
        }
        other => panic!("{other:?}"),
    }

    answer(
        &mut driver,
        &fake,
        &started,
        &call(
            "Making a fox.",
            "generate_image",
            &[("prompt", "a fox in the snow")],
        ),
    );
    let job = fake.last_tool_job();
    assert_eq!(fake.message(&started.message_id).content, "Making a fox.");
    let listed: Vec<String> = fake
        .turn_jobs(&started.message_id)
        .into_iter()
        .map(|j| j.id)
        .collect();
    assert_eq!(listed.len(), 2, "the model call and the generate");
    assert_eq!(listed[1], job);

    let picture = fake.gallery(Some(&job), "gallery/2026-12-06/fox.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        completed(None),
    );

    let assets = fake.assets(&started.message_id);
    assert_eq!(assets.len(), 1);
    assert_eq!(assets[0].role, AssetRole::Output);
    assert_eq!(assets[0].gallery_item_id.as_deref(), Some(picture.as_str()));
    assert_eq!(
        assets[0].path, None,
        "a Gallery picture is listed by id, not by path"
    );

    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Done);
    assert_eq!(message.content, "Making a fox.");
    assert_eq!(message.error, None);
    let parts = fake.parts(&started.message_id);
    assert!(
        matches!(&parts[0], ChatPart::Reply(ReplyPart { call: Some(c), .. }) if c.name == "generate_image")
    );
    let result = results(&parts)[0];
    assert!(result.ok);
    assert_eq!(result.tool.as_deref(), Some("generate_image"));
    assert_eq!(result.blueprint_id.as_deref(), Some("z-image-turbo"));
    assert_eq!(result.images, ["img_1"]);
    assert_eq!(
        response(result),
        json!({"ok": true, "new_images": ["img_1"], "size": "8x6"})
    );
    assert!(
        // A Windows path's `C:\` is `C:\\` in the JSON (an escaped string value's `:\"` is
        // not one).
        !message.parts_json.contains("fox.png") && !message.parts_json.contains(":\\\\"),
        "parts hold handles, never paths: {}",
        message.parts_json
    );
    assert!(!driver.is_running(&thread));
    let updates = fake.updates.borrow();
    assert_eq!(updates.last().unwrap().status, ChatStatus::Done);
    assert!(
        updates.len() <= 4,
        "one write per step, not per token: {}",
        updates.len()
    );
    drop(updates);

    // The next turn reads the picture back under the same handle, with the response.
    let next = send(&mut driver, &fake, &thread, "Make it red");
    let (_, params) = fake.model_job(&next.message_id);
    assert!(params.conversation.system.contains("img_1"));
    let responses: Vec<&Value> = params
        .conversation
        .turns
        .iter()
        .filter_map(|turn| match turn {
            Turn::ToolResponse(value) => Some(value),
            _ => None,
        })
        .collect();
    assert_eq!(
        responses,
        [&json!({"ok": true, "new_images": ["img_1"], "size": "8x6"})]
    );
}

#[test]
fn an_edit_reports_how_much_changed_and_its_raw_files_get_no_handle() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("flux2-klein-4b"));
    let original = fake.gallery(None, "gallery/2026-12-06/fox.png", json!({}));
    let req = SendRequest {
        thread_id: Some(thread.clone()),
        text: "Make the raincoat red".into(),
        images: vec![ChatImageInput::Gallery {
            id: original.clone(),
        }],
        ..SendRequest::default()
    };
    let started = start::send_message(&mut driver, &fake, req).unwrap();
    let (_, params) = fake.model_job(&started.message_id);
    // The picture goes to the model, by its file, in marker order.
    assert_eq!(params.conversation.picture_handles(), ["img_1"]);
    assert_eq!(params.image_paths.len(), 1);
    assert!(params.image_paths[0].ends_with("fox.png"));

    answer(
        &mut driver,
        &fake,
        &started,
        &call(
            "Making the raincoat red.",
            "edit_image",
            &[("image", "img_1"), ("instruction", "make the raincoat red")],
        ),
    );
    let job = fake.last_tool_job();
    let JobSpec::Generate(spec) = &fake.tool_specs()[0] else {
        panic!("an edit is a generate job")
    };
    assert_eq!(spec.keep_untouched.as_ref().map(|k| k.on), Some(true));
    // The keep-untouched pass lists its files while the job runs.
    let raw = fake.png(&format!("chat/{thread}/raw_edit_1.png"));
    fake.db()
        .add_chat_asset(
            &started.message_id,
            AssetRole::RawEdit,
            None,
            Some(&raw.to_string_lossy()),
            "{}",
        )
        .unwrap();
    fake.gallery(
        Some(&job),
        "gallery/2026-12-06/fox_red.png",
        json!({"keepUntouched": {"applied": true, "changedFraction": 0.14}}),
    );
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        completed(None),
    );

    let roles: Vec<AssetRole> = fake
        .assets(&started.message_id)
        .iter()
        .map(|a| a.role)
        .collect();
    assert_eq!(roles, [AssetRole::RawEdit, AssetRole::Output]);
    let result = results(&fake.parts(&started.message_id))[0].clone();
    assert_eq!(result.images, ["img_2"]);
    assert_eq!(
        response(&result),
        json!({"ok": true, "new_images": ["img_2"], "kept_untouched": "14% of the picture changed", "size": "8x6"})
    );
    assert_eq!(result.blueprint_id.as_deref(), Some("flux2-klein-4b"));

    // Read again, the branch keeps both handles and the edit is the latest picture.
    let db = fake.db();
    let branch = db.chat_branch(&started.message_id).unwrap();
    let history = History::read(&db, &branch).unwrap();
    assert_eq!(history.handles.latest(), Some("img_2"));
    assert_eq!(history.handles.iter().count(), 2);
    assert!(history.paths["img_2"].ends_with("fox_red.png"));
    assert_eq!(history.pictures["img_2"].note, "made by edit_image");
    assert_eq!(
        (
            history.pictures["img_2"].width,
            history.pictures["img_2"].height
        ),
        (8, 6)
    );
}

#[test]
fn a_generate_result_says_whether_the_picture_has_the_aspect_asked_for() {
    // The fake's pictures are 8 x 6: that is 4:3, and not 16:9.
    for (aspect, want) in [
        (
            "4:3",
            json!({"ok": true, "new_images": ["img_1"], "size": "8x6", "aspect": "4:3"}),
        ),
        (
            "16:9",
            json!({
                "ok": true,
                "new_images": ["img_1"],
                "size": "8x6",
                "aspect_note": "It was asked for 16:9, but the picture is 8x6, which is not \
                                16:9. Tell the user its real shape."
            }),
        ),
    ] {
        let fake = Fake::new();
        let mut driver = Driver::default();
        let thread = fake.thread(Some("z-image-turbo"));
        let started = send(&mut driver, &fake, &thread, "A man on a balcony");
        answer(
            &mut driver,
            &fake,
            &started,
            &call(
                "Making it.",
                "generate_image",
                &[("prompt", "a man on a balcony"), ("aspect", aspect)],
            ),
        );
        let job = fake.last_tool_job();
        fake.gallery(Some(&job), "gallery/2026-12-08/balcony.png", json!({}));
        end_job(
            &mut driver,
            &fake,
            &started,
            &job,
            JobKind::Generate,
            completed(None),
        );
        let parts = fake.parts(&started.message_id);
        assert_eq!(response(results(&parts)[0]), want, "{aspect}");
    }
}

/// Run one `generate_image` turn with `args` on `fake`, its picture saved as a `width` ×
/// `height` PNG; the call's tool response.
fn generate_with(fake: &Fake, args: &[(&str, &str)], width: u32, height: u32) -> Value {
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, fake, &thread, "A man on a balcony");
    answer(
        &mut driver,
        fake,
        &started,
        &call("Making it.", "generate_image", args),
    );
    let job = fake.last_tool_job();
    let item = fake.gallery(Some(&job), "gallery/2026-12-08/balcony.png", json!({}));
    let path = fake.db().get_gallery_item(&item).unwrap().unwrap().path;
    fs::write(path, encoded(ImageFormat::Png, width, height)).unwrap();
    end_job(
        &mut driver,
        fake,
        &started,
        &job,
        JobKind::Generate,
        completed(None),
    );
    let parts = fake.parts(&started.message_id);
    response(results(&parts)[0])
}

#[test]
fn a_generate_result_reports_the_real_size_and_why_it_differs_from_the_ask() {
    let prompt = ("prompt", "a man on a balcony");
    // On the grid: just the real size.
    let fake = Fake::new();
    assert_eq!(
        generate_with(&fake, &[prompt, ("size", "2048x1152")], 2048, 1152),
        json!({"ok": true, "new_images": ["img_1"], "size": "2048x1152"})
    );
    assert_eq!(
        fake.tool_specs().iter().find_map(|spec| match spec {
            JobSpec::Generate(spec) => Some((
                spec.values.0["width"].clone(),
                spec.values.0["height"].clone()
            )),
            _ => None,
        }),
        Some((json!(2048), json!(1152)))
    );

    // Off the grid: the nearest size, said plainly.
    let fake = Fake::new();
    assert_eq!(
        generate_with(&fake, &[prompt, ("size", "1920x1080")], 1920, 1088),
        json!({
            "ok": true,
            "new_images": ["img_1"],
            "size": "1920x1088",
            "size_note": "It was asked for 1920x1080; the nearest size this Blueprint makes is \
                          1920x1088. Tell the user its real size plainly."
        })
    );

    // Above the Blueprint's maximum: the largest, and an upscale goes further.
    let mut fake = Fake::new();
    fake.install.size.limits.max_width = Some(2048);
    fake.install.size.limits.max_height = Some(2048);
    assert_eq!(
        generate_with(&fake, &[prompt, ("size", "4K")], 2048, 1152),
        json!({
            "ok": true,
            "new_images": ["img_1"],
            "size": "2048x1152",
            "size_note": "It was asked for 4K, which is more than this Blueprint makes, so it \
                          is 2048x1152, the largest it makes at that shape. Tell the user in \
                          one sentence that it is 2048x1152, and that an upscale can make it \
                          bigger."
        })
    );

    // A size and an aspect that disagree: the size wins, and the result says so.
    let fake = Fake::new();
    let response = generate_with(
        &fake,
        &[prompt, ("size", "2048x1152"), ("aspect", "1:1")],
        2048,
        1152,
    );
    assert_eq!(
        response["size_note"],
        "The size 2048x1152 is not 1:1, so the size won over the aspect. Tell the user the \
         picture is 2048x1152, not 1:1."
    );
    assert!(response.get("aspect_note").is_none(), "{response}");

    // A size with the aspect: the aspect is confirmed from the real picture.
    let fake = Fake::new();
    let response = generate_with(
        &fake,
        &[prompt, ("size", "720p"), ("aspect", "16:9")],
        1280,
        720,
    );
    assert_eq!(response["aspect"], "16:9");
    assert!(response.get("size_note").is_none(), "{response}");
}

#[test]
fn an_upscale_with_no_upscaler_shows_the_install_card_and_offers_a_bigger_new_picture() {
    let mut fake = Fake::new();
    for model in &mut fake.install.upscalers {
        model.ready = false;
    }
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let original = fake.gallery(None, "gallery/2026-12-08/fox.png", json!({}));
    let req = SendRequest {
        thread_id: Some(thread),
        text: "Can you make it higher resolution please".into(),
        images: vec![ChatImageInput::Gallery { id: original }],
        ..SendRequest::default()
    };
    let started = start::send_message(&mut driver, &fake, req).unwrap();
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Upscaling it.", "upscale", &[("image", "img_1")]),
    );
    // Nothing was queued; the model hears that the chat offers the install, and why.
    assert!(fake.tool_specs().is_empty());
    let (_, params) = fake.model_job(&started.message_id);
    match params.conversation.turns.last() {
        Some(Turn::ToolResponse(value)) => {
            assert_eq!(value["ok"], json!(false));
            assert_eq!(value["needs_model"], json!(DEFAULT_UPSCALE_ID));
            let error = value["error"].as_str().unwrap();
            assert!(
                error.starts_with("Making a picture bigger needs"),
                "{error}"
            );
            assert!(error.contains("Install card"), "{error}");
            assert!(error.contains("You can't install it yourself"), "{error}");
        }
        other => panic!("{other:?}"),
    }
    let offer = "Making a picture bigger needs a model first. Install it below, then ask again, \
                 or I can make the picture again at a larger size as a new picture.";
    answer(&mut driver, &fake, &started, offer);

    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Done);
    assert_eq!(message.content, offer);
    let parts = fake.parts(&started.message_id);
    assert_eq!(parts.len(), 4, "reply, result, install, reply: {parts:?}");
    assert_eq!(
        parts[2],
        ChatPart::InstallModel(InstallModelPart {
            kind: ModelKind::Upscale,
            id: DEFAULT_UPSCALE_ID.into(),
            name: DEFAULT_UPSCALE_ID.into(),
            size_bytes: None,
            purpose: ModelPurpose::Upscale,
        })
    );
    // The card stays out of what the model reads back next turn.
    let next = send(&mut driver, &fake, &started.thread_id, "Thanks");
    let (_, params) = fake.model_job(&next.message_id);
    let responses = params
        .conversation
        .turns
        .iter()
        .filter(|turn| matches!(turn, Turn::ToolResponse(_)))
        .count();
    assert_eq!(responses, 1);
}

#[test]
fn a_job_the_turn_did_not_queue_is_ignored() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    let job = fake.last_tool_job();

    // The same picture job retried from History: it carries the chat marker, but the turn
    // never listed it.
    let retried = fake.db().create_job(JobKind::Generate, "{}").unwrap().id;
    fake.gallery(Some(&retried), "gallery/2026-12-06/retried.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &retried,
        JobKind::Generate,
        completed(None),
    );
    assert!(fake.assets(&started.message_id).is_empty());
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Running
    );
    assert!(driver.is_running(&thread));

    fake.gallery(Some(&job), "gallery/2026-12-06/fox.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        completed(None),
    );
    assert_eq!(fake.message(&started.message_id).status, ChatStatus::Done);
    let parts_before = fake.message(&started.message_id).parts_json;

    // Once the turn is over, another retry doesn't wake it either.
    let again = fake.db().create_job(JobKind::Generate, "{}").unwrap().id;
    fake.gallery(Some(&again), "gallery/2026-12-06/again.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &again,
        JobKind::Generate,
        completed(None),
    );
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        completed(None),
    );
    assert_eq!(fake.assets(&started.message_id).len(), 1);
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Done);
    assert_eq!(message.parts_json, parts_before);
}

// ---------------------------------------------------------------------------------------
// Inpaint
// ---------------------------------------------------------------------------------------

#[test]
fn inpaint_keeps_the_mask_in_the_thread_before_queueing_the_inpaint() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let dropped = fake.png("prompt-tools/upload_dropped.png");
    let req = SendRequest {
        thread_id: Some(thread.clone()),
        text: "Replace the sky with a storm".into(),
        images: vec![ChatImageInput::File {
            path: dropped.to_string_lossy().into_owned(),
        }],
        ..SendRequest::default()
    };
    let started = start::send_message(&mut driver, &fake, req).unwrap();
    // The dropped picture is copied into the thread and listed by its copy.
    let input = &fake.assets(&started.user_message_id)[0];
    assert_eq!(input.role, AssetRole::Input);
    let input_copy = PathBuf::from(input.path.as_deref().unwrap());
    assert!(input_copy.starts_with(fake.library().join("chat").join(&thread).join("inputs")));

    answer(
        &mut driver,
        &fake,
        &started,
        &call(
            "Replacing the sky.",
            "inpaint",
            &[
                ("image", "img_1"),
                ("area", "the sky"),
                ("prompt", "a stormy sky"),
            ],
        ),
    );
    let select = fake.last_tool_job();
    assert!(matches!(&fake.tool_specs()[0], JobSpec::SelectMask { area, .. } if area == "the sky"));

    // Select by name saved its mask as an upload, which the sweep deletes once no job reads
    // it.
    let upload = fake.png("prompt-tools/upload_mask.png");
    end_job(
        &mut driver,
        &fake,
        &started,
        &select,
        JobKind::SelectMask,
        completed(Some(upload.to_string_lossy().into_owned())),
    );

    let masks: Vec<ChatAsset> = fake
        .assets(&started.message_id)
        .into_iter()
        .filter(|a| a.role == AssetRole::Mask)
        .collect();
    assert_eq!(masks.len(), 1);
    let mask_copy = PathBuf::from(masks[0].path.as_deref().unwrap());
    assert!(mask_copy.starts_with(fake.library().join("chat").join(&thread).join("inputs")));
    assert_eq!(
        *fake.mask_listed_at_queue.borrow(),
        [false, true],
        "the mask was listed before the inpaint was queued"
    );
    let JobSpec::Generate(inpaint) = &fake.tool_specs()[1] else {
        panic!("the inpaint is a generate job")
    };
    let img2img = &inpaint.values.0["img2img"];
    assert_eq!(img2img["maskPath"], json!(mask_copy.to_string_lossy()));
    assert_eq!(img2img["denoise"], json!(1.0));
    assert_eq!(img2img["inpaintArea"], json!("mask"));
    assert_eq!(img2img["path"], json!(input_copy.to_string_lossy()));

    // A restart sweeps every upload no job reads: the copies stay and still pass the input
    // check.
    for file in crate::prompt_tools::unused_library_uploads(&fake.library(), &HashSet::new()) {
        fs::remove_file(file).unwrap();
    }
    assert!(
        !upload.exists() && !dropped.exists(),
        "the uploads were swept"
    );
    for copy in [&mask_copy, &input_copy] {
        assert!(copy.is_file());
        assert!(crate::generate::allowed_input(&fake.library(), copy).is_some());
    }

    let job = fake.last_tool_job();
    fake.gallery(Some(&job), "gallery/2026-12-06/storm.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        completed(None),
    );
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Done);
    let parts = fake.parts(&started.message_id);
    let results = results(&parts);
    assert_eq!(results.len(), 1, "the inpaint pair is one tool call");
    assert_eq!(results[0].images, ["img_2"]);
    assert!(
        !message.parts_json.contains("mask_"),
        "{}",
        message.parts_json
    );
}

// ---------------------------------------------------------------------------------------
// The queue
// ---------------------------------------------------------------------------------------

#[test]
fn chat_jobs_go_ahead_of_waiting_image_work() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let image_work: Vec<String> = (0..2)
        .map(|_| fake.db().create_job(JobKind::Generate, "{}").unwrap().id)
        .collect();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");
    let (model_job, _) = fake.model_job(&started.message_id);
    let order = |fake: &Fake| -> Vec<String> {
        fake.db()
            .list_active_jobs()
            .unwrap()
            .into_iter()
            .map(|j| j.id)
            .collect()
    };
    assert_eq!(
        order(&fake),
        [model_job, image_work[0].clone(), image_work[1].clone()]
    );

    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    // The model job finished; the tool job it asked for goes ahead of the image work too.
    let tool_job = fake.last_tool_job();
    let queue = order(&fake);
    assert_eq!(queue[..1], [tool_job]);
    assert_eq!(queue[1..], image_work[..]);
}

// ---------------------------------------------------------------------------------------
// Installs
// ---------------------------------------------------------------------------------------

#[test]
fn an_uninstalled_blueprint_ends_the_turn_at_the_next_step() {
    let mut fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");

    // Uninstalled while the model thinks: the generate step never runs.
    fake.install
        .blueprints
        .iter_mut()
        .find(|bp| bp.id == "z-image-turbo")
        .unwrap()
        .models_ready = 0;
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    assert!(fake.tool_specs().is_empty());
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Failed);
    assert_eq!(message.error, Some(uninstalled_line("z-image-turbo")));
    assert_eq!(
        message.content, "",
        "the reply promised a picture that wasn't made"
    );
    assert!(!driver.is_running(&thread));
}

#[test]
fn an_uninstalled_chat_model_ends_the_turn_before_the_next_model_call() {
    let mut fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    let job = fake.last_tool_job();
    fake.model_ready = false;
    // The picture failed, so the model would hear it: but the model is gone.
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        ChatJobEnding::Failed("ComfyUI ran out of memory.".into()),
    );
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Failed);
    assert_eq!(
        message.error,
        Some(uninstalled_line(PromptToolsModelId::Qwen9B.name()))
    );
    let calls = fake
        .turn_jobs(&started.message_id)
        .into_iter()
        .filter(|j| j.kind == JobKind::Chat)
        .count();
    assert_eq!(calls, 1, "no second model call was queued");
    // The open call still got its result, for the thread's next turn.
    let parts = fake.parts(&started.message_id);
    let result = results(&parts)[0];
    assert!(!result.ok);
    assert_eq!(
        response(result)["error"],
        json!(uninstalled_line(PromptToolsModelId::Qwen9B.name()))
    );

    // With no chat model, nothing can be sent.
    let req = SendRequest {
        thread_id: Some(thread.clone()),
        text: "hello".into(),
        ..SendRequest::default()
    };
    assert!(start::send_message(&mut driver, &fake, req).is_err());
}

// ---------------------------------------------------------------------------------------
// Failures, retries and blocks
// ---------------------------------------------------------------------------------------

#[test]
fn a_failed_step_goes_back_to_the_model_with_its_error() {
    let mut fake = Fake::new();
    fake.install.segmentation_ready = false;
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let original = fake.gallery(None, "gallery/2026-12-06/fox.png", json!({}));
    let req = SendRequest {
        thread_id: Some(thread.clone()),
        text: "Cut it out".into(),
        images: vec![ChatImageInput::Gallery { id: original }],
        ..SendRequest::default()
    };
    let started = start::send_message(&mut driver, &fake, req).unwrap();
    answer(
        &mut driver,
        &fake,
        &started,
        &call(
            "Cutting it out.",
            "remove_background",
            &[("image", "img_1")],
        ),
    );
    // Nothing could be queued; the model hears why in its next call.
    let (_, params) = fake.model_job(&started.message_id);
    match params.conversation.turns.last() {
        Some(Turn::ToolResponse(value)) => {
            assert_eq!(value["ok"], json!(false));
            assert_eq!(value["needs_model"], json!("WeVisOne-VL 4B"));
            assert!(
                value["error"].as_str().unwrap().contains("WeVisOne-VL"),
                "{value}"
            );
        }
        other => panic!("{other:?}"),
    }
    let reply = "Removing the background needs a model first. Install it below, then ask again.";
    answer(&mut driver, &fake, &started, reply);
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Done);
    assert_eq!(message.content, reply);
    // The message carries the Install card for WeVisOne-VL (#476).
    let parts = fake.parts(&started.message_id);
    assert_eq!(parts.len(), 4, "reply, result, install, reply: {parts:?}");
    assert_eq!(
        parts[2],
        ChatPart::InstallModel(InstallModelPart {
            kind: ModelKind::ControlModel,
            id: crate::control_models::SEGMENTATION_ENTRY_ID.into(),
            name: "WeVisOne-VL 4B".into(),
            size_bytes: None,
            purpose: ModelPurpose::RemoveBackground,
        })
    );
}

#[test]
fn a_safety_block_ends_the_turn_and_the_result_says_so() {
    let mut fake = Fake::new();
    fake.install.refuse = Some(crate::safety::prompt_filter::PROMPT_REFUSED.into());
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make something");
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making it.", "generate_image", &[("prompt", "something")]),
    );
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Failed);
    assert_eq!(message.error.as_deref(), Some(super::machine::BLOCKED_LINE));
    let parts = fake.parts(&started.message_id);
    assert_eq!(
        response(results(&parts)[0])["error"],
        json!(super::driver::BLOCKED_RESULT)
    );
    let calls = fake
        .turn_jobs(&started.message_id)
        .iter()
        .filter(|j| j.kind == JobKind::Chat)
        .count();
    assert_eq!(calls, 1, "no model call follows a block");
}

#[test]
fn a_paused_model_call_holds_the_turn_until_it_answers() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");
    let (model_job, _) = fake.model_job(&started.message_id);
    end_job(
        &mut driver,
        &fake,
        &started,
        &model_job,
        JobKind::Chat,
        ChatJobEnding::Paused,
    );
    assert!(driver.is_running(&thread));
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Running
    );
    // Resumed, it answers: the tool step runs instead of waiting for ever.
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    assert_eq!(fake.tool_specs().len(), 1);
}

#[test]
fn a_cancel_from_the_queue_stops_the_turn_and_cancels_the_rest() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make two foxes");
    answer(
        &mut driver,
        &fake,
        &started,
        &call(
            "Making two foxes.",
            "generate_image",
            &[("prompt", "a fox"), ("count", "2")],
        ),
    );
    let jobs: Vec<String> = fake
        .tool_jobs
        .borrow()
        .iter()
        .map(|(id, _)| id.clone())
        .collect();
    assert_eq!(jobs.len(), 2);
    fake.gallery(Some(&jobs[0]), "gallery/2026-12-06/fox1.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &jobs[0],
        JobKind::Generate,
        completed(None),
    );
    end_job(
        &mut driver,
        &fake,
        &started,
        &jobs[1],
        JobKind::Generate,
        ChatJobEnding::Cancelled,
    );
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Cancelled);
    // The finished picture stays.
    assert_eq!(fake.assets(&started.message_id).len(), 1);
    assert!(!driver.is_running(&thread));
}

/// The ids of the tool jobs queued so far.
fn tool_job_ids(fake: &Fake) -> Vec<String> {
    fake.tool_jobs
        .borrow()
        .iter()
        .map(|(id, _)| id.clone())
        .collect()
}

/// The chat model jobs message `id`'s turn queued.
fn model_calls(fake: &Fake, id: &str) -> usize {
    fake.turn_jobs(id)
        .iter()
        .filter(|job| job.kind == JobKind::Chat)
        .count()
}

/// Send "Make two foxes" and let the model ask for two pictures.
fn making_two_foxes(driver: &mut Driver, fake: &Fake, thread: &str) -> ChatTurnStarted {
    let started = send(driver, fake, thread, "Make two foxes");
    answer(
        driver,
        fake,
        &started,
        &call(
            "Making two foxes.",
            "generate_image",
            &[("prompt", "a fox"), ("count", "2")],
        ),
    );
    started
}

#[test]
fn stop_while_thinking_cancels_the_model_call_and_ends_the_turn() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");
    let (model_job, _) = fake.model_job(&started.message_id);

    driver.stop(&fake, &thread);

    assert!(!driver.is_running(&thread));
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Cancelled);
    assert_eq!(message.error, None);
    assert_eq!(*fake.cancelled.borrow(), [model_job]);
    assert!(fake.open_jobs(&started.message_id).is_empty());

    // The model's late answer (it was mid-write) wakes nothing.
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    assert!(fake.tool_specs().is_empty());
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Cancelled
    );
}

#[test]
fn stop_while_making_keeps_finished_pictures_and_cancels_the_rest() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = making_two_foxes(&mut driver, &fake, &thread);
    let jobs = tool_job_ids(&fake);
    fake.gallery(Some(&jobs[0]), "gallery/2026-12-06/fox1.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &jobs[0],
        JobKind::Generate,
        completed(None),
    );

    driver.stop(&fake, &thread);

    assert!(!driver.is_running(&thread));
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Cancelled);
    assert_eq!(*fake.cancelled.borrow(), [jobs[1].clone()]);
    assert_eq!(fake.status(&jobs[1]), JobStatus::Cancelled);
    assert!(fake.open_jobs(&started.message_id).is_empty());
    // The finished picture stays, and the step's result names it.
    let outputs = fake.assets(&started.message_id);
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].role, AssetRole::Output);
    let parts = fake.parts(&started.message_id);
    let result = results(&parts)[0];
    assert!(!result.ok);
    assert_eq!(result.images.len(), 1);
    assert_eq!(response(result)["error"], "Stopped by the user.");
    assert_eq!(
        model_calls(&fake, &started.message_id),
        1,
        "no model call follows a stop"
    );
}

#[test]
fn stop_cancels_every_open_job_the_turn_listed() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = making_two_foxes(&mut driver, &fake, &thread);
    // A job listed for the turn that its current step doesn't know about.
    let stray = {
        let db = fake.db();
        let job = db.create_job(JobKind::Upscale, "{}").unwrap();
        db.add_chat_turn_job(&started.message_id, &job.id).unwrap();
        job.id
    };

    driver.stop(&fake, &thread);

    let mut cancelled = fake.cancelled.borrow().clone();
    cancelled.sort();
    let mut want = tool_job_ids(&fake);
    want.push(stray);
    want.sort();
    assert_eq!(cancelled, want);
    assert!(fake.open_jobs(&started.message_id).is_empty());
}

#[test]
fn stop_does_nothing_without_a_running_turn() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let other = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");

    driver.stop(&fake, &other);

    assert!(driver.is_running(&thread));
    assert!(fake.cancelled.borrow().is_empty());
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Running
    );
}

#[test]
fn a_thread_or_branch_is_not_deleted_while_its_turn_runs() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let other = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");
    let user = fake.message(&started.message_id).parent_id.unwrap();

    // Refused, and nothing is touched: the turn carries on.
    assert_eq!(
        driver.delete_thread(&fake, &thread),
        Err(DELETE_WHILE_RUNNING.to_string())
    );
    assert_eq!(
        driver.delete_branch(&fake, &user),
        Err(DELETE_WHILE_RUNNING.to_string())
    );
    assert!(driver.is_running(&thread));
    assert_eq!(fake.message(&user).thread_id, thread);
    assert!(fake.cancelled.borrow().is_empty());
    // Another thread is free to go.
    assert_eq!(driver.delete_thread(&fake, &other), Ok(true));

    // Once the turn is stopped, both work.
    driver.stop(&fake, &thread);
    assert_eq!(driver.delete_branch(&fake, &user), Ok(thread.clone()));
    assert!(fake.db().get_chat_message(&user).unwrap().is_none());
    assert_eq!(driver.delete_thread(&fake, &thread), Ok(true));
    assert_eq!(
        driver.delete_branch(&fake, &user),
        Err(store::MESSAGE_GONE.to_string())
    );
}

#[test]
fn the_model_picked_runs_the_next_turn_and_waits_while_one_runs() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let blueprints = fake.install.blueprints.clone();
    // A thread an older build started on a Blueprint that can't edit.
    let thread = fake.thread(Some("z-image-turbo"));
    let other = fake.thread(Some("z-image-turbo"));
    driver
        .set_thread_blueprint(&fake, Some(&thread), "flux2-klein-4b", &blueprints)
        .unwrap();

    let started = send(&mut driver, &fake, &thread, "Make a fox");
    // While the turn runs its thread keeps the model it started with; others can change.
    assert_eq!(
        driver.set_thread_blueprint(&fake, Some(&thread), "flux2-klein-4b", &blueprints),
        Err(PICK_WHILE_RUNNING.to_string())
    );
    assert_eq!(
        driver.set_thread_blueprint(&fake, Some(&other), "flux2-klein-4b", &blueprints),
        Ok(())
    );
    assert_eq!(
        driver.set_thread_blueprint(&fake, None, "flux2-klein-4b", &blueprints),
        Ok(())
    );
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    // The new picture comes from the model picked.
    match fake.tool_specs().as_slice() {
        [JobSpec::Generate(spec)] => assert_eq!(spec.blueprint_id, "flux2-klein-4b"),
        other => panic!("{other:?}"),
    }

    // Once the turn is stopped the thread can change again.
    driver.stop(&fake, &thread);
    assert_eq!(
        driver.set_thread_blueprint(&fake, Some(&thread), "flux2-klein-4b", &blueprints),
        Ok(())
    );
}

#[test]
fn a_send_with_no_thread_starts_one_on_the_blueprint_chosen_for_it() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let req = SendRequest {
        text: "Make a fox".into(),
        new_thread_blueprint_id: Some("flux2-klein-4b".into()),
        ..SendRequest::default()
    };
    let started = start::send_message(&mut driver, &fake, req).unwrap();
    let thread = fake
        .db()
        .get_chat_thread(&started.thread_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        store::ChatThreadSettings::parse(&thread.settings_json)
            .blueprint_id
            .as_deref(),
        Some("flux2-klein-4b")
    );
}

#[test]
fn clearing_the_queue_counts_as_stop() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = making_two_foxes(&mut driver, &fake, &thread);
    let jobs = tool_job_ids(&fake);
    // A clear cancels every waiting job and tells the chat about each.
    for job in &jobs {
        end_job(
            &mut driver,
            &fake,
            &started,
            job,
            JobKind::Generate,
            ChatJobEnding::Cancelled,
        );
    }
    assert!(!driver.is_running(&thread));
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Cancelled
    );
    assert_eq!(model_calls(&fake, &started.message_id), 1);
    assert!(fake.open_jobs(&started.message_id).is_empty());

    // A clear while the model thinks stops the turn the same way.
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");
    let (model_job, _) = fake.model_job(&started.message_id);
    end_job(
        &mut driver,
        &fake,
        &started,
        &model_job,
        JobKind::Chat,
        ChatJobEnding::Cancelled,
    );
    assert!(!driver.is_running(&thread));
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Cancelled
    );
}

#[test]
fn a_paused_picture_job_holds_the_turn_until_it_is_resumed() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    let job = fake.last_tool_job();
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        ChatJobEnding::Paused,
    );
    assert!(driver.is_running(&thread));
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Running
    );
    assert!(fake.cancelled.borrow().is_empty(), "a pause is not a stop");

    // Resumed, it finishes, and the turn ends with its answer.
    fake.gallery(Some(&job), "gallery/2026-12-06/fox.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        completed(None),
    );
    assert!(!driver.is_running(&thread));
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Done);
    assert_eq!(message.content, "Making a fox.");
}

#[test]
fn stopping_a_paused_turn_cancels_the_paused_job() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    let job = fake.last_tool_job();
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        ChatJobEnding::Paused,
    );

    driver.stop(&fake, &thread);

    assert_eq!(fake.status(&job), JobStatus::Cancelled);
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Cancelled
    );
    assert!(!driver.is_running(&thread));
}

#[test]
fn a_library_move_holds_the_next_step_and_the_turn_carries_on_after() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");

    // The move shuts the gate while the model is writing; its drain waits for the turns.
    fake.relocating.set(true);
    driver.hold_for_move();
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    assert!(fake.tool_specs().is_empty(), "no step starts during a move");
    assert!(driver.is_running(&thread));
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Running);

    // Still held: nothing moves on.
    driver.carry_on_after_move(&fake);
    assert!(fake.tool_specs().is_empty());

    // The move failed and the gate opened again: the held step runs, and the turn finishes.
    fake.relocating.set(false);
    driver.carry_on_after_move(&fake);
    assert_eq!(fake.tool_specs().len(), 1);
    let job = fake.last_tool_job();
    fake.gallery(Some(&job), "gallery/2026-12-06/fox.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &job,
        JobKind::Generate,
        completed(None),
    );
    assert!(!driver.is_running(&thread));
    assert_eq!(fake.message(&started.message_id).status, ChatStatus::Done);
}

#[test]
fn a_step_due_while_the_gate_is_held_waits_without_the_drain() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = send(&mut driver, &fake, &thread, "Make a fox");

    // The model answers after the gate shut but before the drain reached the turns.
    fake.relocating.set(true);
    answer(
        &mut driver,
        &fake,
        &started,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    assert!(
        fake.tool_specs().is_empty(),
        "the step waits instead of meeting the queue's refusal"
    );
    assert_eq!(
        fake.message(&started.message_id).status,
        ChatStatus::Running
    );

    fake.relocating.set(false);
    driver.carry_on_after_move(&fake);
    assert_eq!(fake.tool_specs().len(), 1);
}

#[test]
fn a_library_move_that_restarts_the_app_leaves_an_interrupted_turn_and_no_jobs() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let started = making_two_foxes(&mut driver, &fake, &thread);
    let jobs = tool_job_ids(&fake);
    fake.gallery(Some(&jobs[0]), "gallery/2026-12-06/fox1.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &started,
        &jobs[0],
        JobKind::Generate,
        completed(None),
    );
    fake.relocating.set(true);
    driver.hold_for_move();
    // The move worked: the app restarts with the gate still held, and launch recovers.
    drop(driver);

    let recovered = super::recover::recover(&fake.db()).unwrap();
    assert_eq!(
        recovered.messages,
        std::slice::from_ref(&started.message_id)
    );
    assert_eq!(recovered.jobs, [jobs[1].clone()]);
    let message = fake.message(&started.message_id);
    assert_eq!(message.status, ChatStatus::Interrupted);
    assert_eq!(
        message.error.as_deref(),
        Some(super::recover::APP_CLOSED_LINE)
    );
    assert!(fake.open_jobs(&started.message_id).is_empty());
    assert_eq!(
        fake.assets(&started.message_id).len(),
        1,
        "the picture stays"
    );
}

// ---------------------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------------------

#[test]
fn retry_and_edit_add_siblings_and_keep_the_old_versions() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let picture = fake.gallery(None, "gallery/2026-12-06/fox.png", json!({}));
    let req = SendRequest {
        thread_id: Some(thread.clone()),
        text: "a fox".into(),
        images: vec![ChatImageInput::Gallery {
            id: picture.clone(),
        }],
        approved_blueprint_id: Some("flux2-klein-4b".into()),
        ..SendRequest::default()
    };
    let first = start::send_message(&mut driver, &fake, req).unwrap();

    // One turn per thread at a time.
    let busy = SendRequest {
        thread_id: Some(thread.clone()),
        text: "and another".into(),
        ..SendRequest::default()
    };
    assert_eq!(
        start::send_message(&mut driver, &fake, busy).unwrap_err(),
        BUSY
    );
    assert_eq!(
        start::retry(&mut driver, &fake, &first.message_id).unwrap_err(),
        BUSY
    );
    answer(&mut driver, &fake, &first, "A fox, coming up?");

    let retried = start::retry(&mut driver, &fake, &first.message_id).unwrap();
    assert_eq!(retried.user_message_id, first.user_message_id);
    assert_ne!(retried.message_id, first.message_id);
    let reply = fake.message(&retried.message_id);
    assert_eq!(
        reply.parent_id.as_deref(),
        Some(first.user_message_id.as_str())
    );
    assert_eq!(reply.role, ChatRole::Assistant);
    let view = store::thread_view(&fake.db(), &thread).unwrap();
    assert_eq!(
        view.thread.head_message_id.as_deref(),
        Some(retried.message_id.as_str())
    );
    assert_eq!(
        (
            view.messages[1].sibling_index,
            view.messages[1].sibling_count
        ),
        (1, 2)
    );
    // It answers the same message, picture (sent at the current picture's size) and
    // approval included.
    let (_, params) = fake.model_job(&retried.message_id);
    match params.conversation.turns.last() {
        Some(Turn::User(parts)) => assert_eq!(
            parts,
            &[
                UserPart::Picture(PicturePart {
                    handle: "img_1".into(),
                    max_side: Some(CURRENT_PICTURE_SIDE),
                }),
                UserPart::Text("a fox".into())
            ]
        ),
        other => panic!("{other:?}"),
    }
    answer(&mut driver, &fake, &retried, "Here you go.");

    let edited = start::edit_message(&mut driver, &fake, &first.user_message_id, "a cat").unwrap();
    assert_ne!(edited.user_message_id, first.user_message_id);
    let user = fake.message(&edited.user_message_id);
    assert_eq!(
        (user.content.as_str(), user.parent_id.as_deref()),
        ("a cat", None)
    );
    let pictures = fake.assets(&edited.user_message_id);
    assert_eq!(pictures.len(), 1);
    assert_eq!(
        pictures[0].gallery_item_id.as_deref(),
        Some(picture.as_str())
    );
    assert_eq!(
        super::parts::approved_blueprint(&fake.parts(&edited.user_message_id)).as_deref(),
        Some("flux2-klein-4b")
    );
    let view = store::thread_view(&fake.db(), &thread).unwrap();
    assert_eq!(
        view.thread.head_message_id.as_deref(),
        Some(edited.message_id.as_str())
    );
    assert_eq!(
        (
            view.messages[0].sibling_index,
            view.messages[0].sibling_count
        ),
        (1, 2)
    );
    answer(&mut driver, &fake, &edited, "A cat.");

    // Nothing was deleted: every version is still there.
    for id in [
        &first.message_id,
        &retried.message_id,
        &first.user_message_id,
    ] {
        assert!(fake.db().get_chat_message(id).unwrap().is_some());
    }
    assert_eq!(
        start::retry(&mut driver, &fake, &first.user_message_id).unwrap_err(),
        "Only a reply can be retried."
    );
    assert_eq!(
        start::edit_message(&mut driver, &fake, &first.message_id, "x").unwrap_err(),
        "Only your own messages can be edited."
    );
}

#[test]
fn continue_from_branches_from_the_picture_and_makes_it_the_latest() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let first = send(&mut driver, &fake, &thread, "Make a fox");
    answer(
        &mut driver,
        &fake,
        &first,
        &call("Making a fox.", "generate_image", &[("prompt", "a fox")]),
    );
    let job = fake.last_tool_job();
    let fox = fake.gallery(Some(&job), "gallery/2026-12-06/fox.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &first,
        &job,
        JobKind::Generate,
        completed(None),
    );
    let second = send(&mut driver, &fake, &thread, "Now a cat");
    answer(
        &mut driver,
        &fake,
        &second,
        &call("Making a cat.", "generate_image", &[("prompt", "a cat")]),
    );
    let job = fake.last_tool_job();
    fake.gallery(Some(&job), "gallery/2026-12-06/cat.png", json!({}));
    end_job(
        &mut driver,
        &fake,
        &second,
        &job,
        JobKind::Generate,
        completed(None),
    );

    let req = SendRequest {
        thread_id: Some(thread.clone()),
        text: "Make it red".into(),
        continue_from: Some(ChatPictureRef {
            message_id: first.message_id.clone(),
            idx: 0,
        }),
        ..SendRequest::default()
    };
    let branched = start::send_message(&mut driver, &fake, req).unwrap();
    let user = fake.message(&branched.user_message_id);
    assert_eq!(user.parent_id.as_deref(), Some(first.message_id.as_str()));
    let (_, params) = fake.model_job(&branched.message_id);
    assert!(
        params.conversation.system.contains("img_1"),
        "{}",
        params.conversation.system
    );
    assert!(
        !params.conversation.system.contains("img_2"),
        "the cat is on another branch"
    );
    assert_eq!(
        fake.assets(&branched.user_message_id)[0]
            .gallery_item_id
            .as_deref(),
        Some(fox.as_str())
    );
}

/// Make a picture in `thread` with `text`, and save it to the Gallery as `name`. Returns
/// the turn and the Gallery id.
fn make_picture(
    driver: &mut Driver,
    fake: &Fake,
    thread: &str,
    text: &str,
    name: &str,
) -> (ChatTurnStarted, String) {
    let started = send(driver, fake, thread, text);
    answer(
        driver,
        fake,
        &started,
        &call("Making it.", "generate_image", &[("prompt", text)]),
    );
    let job = fake.last_tool_job();
    let id = fake.gallery(Some(&job), &format!("gallery/2026-12-06/{name}"), json!({}));
    end_job(
        driver,
        fake,
        &started,
        &job,
        JobKind::Generate,
        completed(None),
    );
    (started, id)
}

#[test]
fn handles_stay_put_when_a_gallery_picture_is_deleted() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(Some("z-image-turbo"));
    let (_, fox) = make_picture(&mut driver, &fake, &thread, "Make a fox", "fox.png");
    let (second, cat) = make_picture(&mut driver, &fake, &thread, "Now a cat", "cat.png");
    // The cat, listed a second time: the next message continues from it.
    let req = SendRequest {
        thread_id: Some(thread.clone()),
        text: "Make it red".into(),
        continue_from: Some(ChatPictureRef {
            message_id: second.message_id.clone(),
            idx: 0,
        }),
        ..SendRequest::default()
    };
    let third = start::send_message(&mut driver, &fake, req).unwrap();
    let read = || {
        let db = fake.db();
        History::read(&db, &db.chat_branch(&third.message_id).unwrap()).unwrap()
    };
    let handles = |history: &History| -> Vec<(String, bool)> {
        history
            .handles
            .iter()
            .map(|e| (e.handle.clone(), e.picture.is_deleted()))
            .collect()
    };
    let before = read();
    assert_eq!(
        handles(&before),
        [("img_1".to_string(), false), ("img_2".to_string(), false)]
    );

    // The fox goes: it keeps img_1, so the cat is still img_2, as older replies named it.
    fake.db().delete_gallery_items(&[fox]).unwrap();
    let history = read();
    assert_eq!(
        handles(&history),
        [("img_1".to_string(), true), ("img_2".to_string(), false)]
    );
    assert_eq!(history.handles.latest(), Some("img_2"));
    assert_eq!(history.paths.get("img_2"), before.paths.get("img_2"));
    assert!(!history.paths.contains_key("img_1"));
    assert_eq!(history.pictures["img_1"].note, "a picture that was deleted");

    // The cat goes too: both rows that listed it still share img_2, and the message that
    // sent it shows a note where the picture was.
    fake.db().delete_gallery_items(&[cat]).unwrap();
    let history = read();
    assert_eq!(
        handles(&history),
        [("img_1".to_string(), true), ("img_2".to_string(), true)]
    );
    assert_eq!(history.handles.latest(), None);
    let Some(Turn::User(parts)) = history.turns.iter().rfind(|t| matches!(t, Turn::User(_))) else {
        panic!("a user turn");
    };
    assert_eq!(
        parts,
        &[
            UserPart::Text("\n[Picture img_2 was deleted]\n".into()),
            UserPart::Text("Make it red".into()),
        ]
    );
}

#[test]
fn a_message_with_nothing_in_it_or_a_picture_that_cannot_be_used_writes_nothing() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    let thread = fake.thread(None);
    let empty = SendRequest {
        thread_id: Some(thread.clone()),
        text: "   ".into(),
        ..SendRequest::default()
    };
    assert!(start::send_message(&mut driver, &fake, empty).is_err());
    let outside = fake.png("secret.png");
    let bad = SendRequest {
        thread_id: Some(thread.clone()),
        text: "use this".into(),
        images: vec![ChatImageInput::File {
            path: outside.to_string_lossy().into_owned(),
        }],
        ..SendRequest::default()
    };
    assert!(start::send_message(&mut driver, &fake, bad).is_err());
    let view = store::thread_view(&fake.db(), &thread).unwrap();
    assert!(view.messages.is_empty());
    assert_eq!(view.thread.title, "");

    // No thread given: a new one is made, and taken back when the message can't be sent.
    let before = fake.db().list_chat_threads().unwrap().len();
    let bad = SendRequest {
        text: "use this".into(),
        images: vec![ChatImageInput::File {
            path: outside.to_string_lossy().into_owned(),
        }],
        ..SendRequest::default()
    };
    assert!(start::send_message(&mut driver, &fake, bad).is_err());
    assert_eq!(fake.db().list_chat_threads().unwrap().len(), before);
    let fresh = SendRequest {
        text: "a fox".into(),
        ..SendRequest::default()
    };
    let started = start::send_message(&mut driver, &fake, fresh).unwrap();
    assert_eq!(fake.db().list_chat_threads().unwrap().len(), before + 1);
    assert!(driver.is_running(&started.thread_id));
}

#[test]
fn the_thinking_switch_reaches_the_model_call() {
    let fake = Fake::new();
    let mut driver = Driver::default();
    store::set_thinking(&fake.db(), false).unwrap();
    let thread = fake.thread(None);
    let started = send(&mut driver, &fake, &thread, "hello");
    let (_, params) = fake.model_job(&started.message_id);
    assert!(!params.thinking);
    assert_eq!(params.max_length, 1024);
}
