//! Startup recovery for chat turns (spec #391, 4.5).
//!
//! A turn's memory lives in the driver ([`super::driver`]), so a quit or a crash mid-turn
//! loses it. `gpu_jobs::restore_on_startup` brings the job that was running back paused, but
//! nothing would ever drive that turn again. So at launch, after the queue is restored and
//! before the upload sweep (which then frees the files only those jobs read):
//!
//! - every message still `pending` or `running` is marked `interrupted`, with
//!   [`APP_CLOSED_LINE`] as its error; its text, parts and pictures stay;
//! - every job its turn listed in `chat_turn_jobs` that is still waiting, running or paused
//!   is cancelled, so no orphan job runs for a turn that is gone.
//!
//! A library move that worked restarts the app with its turns held, so this is also where
//! they end.

use super::driver::open_turn_jobs;
use crate::commands::AppState;
use crate::db::{ChatMessageUpdate, ChatStatus, Db, JobStatus, Transition};
use tauri::{AppHandle, Manager};

/// What an interrupted message says.
pub(crate) const APP_CLOSED_LINE: &str = "This turn was interrupted when the app closed.";

/// The error a job of an interrupted turn is cancelled with.
const JOB_CANCELLED: &str = "Cancelled: its chat turn was interrupted when the app closed.";

/// What [`recover`] did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Recovered {
    /// The messages it marked interrupted.
    pub(crate) messages: Vec<String>,
    /// The jobs it cancelled.
    pub(crate) jobs: Vec<String>,
}

/// Mark every unfinished turn interrupted and cancel its leftover jobs (see the module
/// docs). Running it again finds nothing more to do.
///
/// # Errors
/// On a DB error.
pub(crate) fn recover(db: &Db) -> Result<Recovered, String> {
    let mut done = Recovered::default();
    for message in db.unfinished_chat_messages()? {
        for job in open_turn_jobs(db, &message.id)? {
            if let Transition::Moved { .. } =
                db.transition_job(&job.id, JobStatus::Cancelled, Some(JOB_CANCELLED))?
            {
                done.jobs.push(job.id);
            }
        }
        let update = ChatMessageUpdate {
            status: Some(ChatStatus::Interrupted),
            error: Some(Some(APP_CLOSED_LINE.to_string())),
            ..ChatMessageUpdate::default()
        };
        if db.update_chat_message(&message.id, &update)?.is_some() {
            done.messages.push(message.id);
        }
    }
    Ok(done)
}

/// [`recover`] on the app's library. Called once at launch, after
/// `gpu_jobs::restore_on_startup` and before `prompt_tools::sweep_uploads`, while no worker
/// runs and no window is open.
///
/// # Errors
/// On a DB error.
pub(crate) fn recover_on_startup(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let done = recover(&db)?;
    if !done.messages.is_empty() {
        log::info!(
            "chat: marked {} interrupted turn(s) and cancelled {} leftover job(s)",
            done.messages.len(),
            done.jobs.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::{temp_db, walk};
    use crate::db::{AssetRole, ChatRole, JobKind, NewChatMessage};

    /// A message from `role` in `thread`, after `parent`, with `status`.
    fn say(
        db: &Db,
        thread: &str,
        parent: Option<&str>,
        role: ChatRole,
        status: ChatStatus,
        text: &str,
    ) -> String {
        db.insert_chat_message(&NewChatMessage {
            thread_id: thread,
            parent_id: parent,
            role,
            status,
            content: text,
            parts_json: "[]",
        })
        .unwrap()
        .id
    }

    /// A job of `kind`, listed on message `message`'s turn, walked along `path`.
    fn turn_job(db: &Db, message: &str, kind: JobKind, path: &[JobStatus]) -> String {
        let id = db.create_job(kind, "{}").unwrap().id;
        db.add_chat_turn_job(message, &id).unwrap();
        walk(db, &id, path);
        id
    }

    fn status(db: &Db, id: &str) -> JobStatus {
        db.get_job(id).unwrap().unwrap().status
    }

    #[test]
    fn an_interrupted_turn_is_marked_and_leaves_no_orphan_jobs() {
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("Foxes", "{}").unwrap().id;
        let user = say(db, &thread, None, ChatRole::User, ChatStatus::Done, "Foxes");
        let reply = say(
            db,
            &thread,
            Some(&user),
            ChatRole::Assistant,
            ChatStatus::Running,
            "Making two foxes.",
        );
        let llm = turn_job(
            db,
            &reply,
            JobKind::Chat,
            &[JobStatus::Running, JobStatus::Completed],
        );
        let made = turn_job(
            db,
            &reply,
            JobKind::Generate,
            &[JobStatus::Running, JobStatus::Completed],
        );
        // The job that was running when the app closed: launch brought it back paused.
        let paused = turn_job(
            db,
            &reply,
            JobKind::Generate,
            &[JobStatus::Running, JobStatus::Paused],
        );
        let waiting = turn_job(db, &reply, JobKind::Generate, &[]);
        let picture = db
            .add_gallery_item(Some(&made), "gallery/fox.png", None, "{}")
            .unwrap()
            .id;
        db.add_chat_asset(&reply, AssetRole::Output, Some(&picture), None, "{}")
            .unwrap();
        // Image work the chat never queued stays in the queue.
        let image_work = db.create_job(JobKind::Generate, "{}").unwrap().id;

        let done = recover(db).unwrap();
        assert_eq!(done.messages, std::slice::from_ref(&reply));
        assert_eq!(done.jobs, [paused.clone(), waiting.clone()]);

        let message = db.get_chat_message(&reply).unwrap().unwrap();
        assert_eq!(message.status, ChatStatus::Interrupted);
        assert_eq!(message.error.as_deref(), Some(APP_CLOSED_LINE));
        assert_eq!(message.content, "Making two foxes.", "the text stays");
        assert_eq!(
            db.list_chat_assets(&reply).unwrap().len(),
            1,
            "the finished picture stays"
        );
        assert_eq!(status(db, &llm), JobStatus::Completed);
        assert_eq!(status(db, &made), JobStatus::Completed);
        assert_eq!(status(db, &paused), JobStatus::Cancelled);
        assert_eq!(status(db, &waiting), JobStatus::Cancelled);
        let left: Vec<String> = db
            .list_active_jobs()
            .unwrap()
            .into_iter()
            .map(|j| j.id)
            .collect();
        assert_eq!(left, [image_work]);
    }

    #[test]
    fn a_turn_that_never_started_is_marked_too_and_finished_ones_are_left_alone() {
        let t = temp_db();
        let db = &t.db;
        let thread = db.create_chat_thread("", "{}").unwrap().id;
        let user = say(db, &thread, None, ChatRole::User, ChatStatus::Done, "Hi");
        let pending = say(
            db,
            &thread,
            Some(&user),
            ChatRole::Assistant,
            ChatStatus::Pending,
            "",
        );
        let finished = say(
            db,
            &thread,
            Some(&user),
            ChatRole::Assistant,
            ChatStatus::Cancelled,
            "",
        );

        assert_eq!(
            recover(db).unwrap().messages,
            std::slice::from_ref(&pending)
        );
        assert_eq!(
            db.get_chat_message(&pending).unwrap().unwrap().status,
            ChatStatus::Interrupted
        );
        let left = db.get_chat_message(&finished).unwrap().unwrap();
        assert_eq!(left.status, ChatStatus::Cancelled);
        assert_eq!(left.error, None);

        assert_eq!(recover(db).unwrap(), Recovered::default(), "nothing left");
    }
}
