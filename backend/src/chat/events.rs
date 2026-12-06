//! The in-app channel that tells Chat's turn driver how each job a chat turn queued ended.
//!
//! The job runner sends one [`ChatJobEnded`] for every job with a chat marker
//! ([`crate::gpu_jobs::job_chat_ref`]): a chat model call with its reply, or a generate,
//! upscale, Select by name or Remove background job a tool asked for. Cancelling a waiting
//! or paused one sends one too. Nothing goes to the screens here: they follow the job's own
//! `jobs://progress` events, and the turn driver (#410) writes the thread.
//!
//! Anyone may [`subscribe`]; an event nobody listens for is dropped.

use super::agent::parse::{AgentReply, ReplyError};
use crate::db::{Job, JobKind};
use crate::ipc::ChatJobRef;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

/// How a job a chat turn queued ended.
// Only tests read it until the turn driver lands (#410).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChatJobEnding {
    /// A chat model call answered. The reply carries the reasoning, which goes nowhere
    /// else: it is never saved with the job.
    Reply(AgentReply),
    /// A chat model call answered, but the answer can't be used (the turn retries once with
    /// the error). The job ended failed with this as its error.
    BadReply(ReplyError),
    /// A tool's job finished. Its pictures are found by job id (`Db::list_gallery_by_job`).
    Completed {
        /// The mask a Select by name job made; `None` when it found nothing, and for every
        /// other kind of job.
        mask_path: Option<String>,
        /// The job's closing status line ("Couldn't find …" for a Select by name that found
        /// nothing).
        message: String,
    },
    /// The job failed with this message.
    Failed(String),
    /// The user paused the job; it holds the lane until resumed or cancelled.
    Paused,
    /// The user cancelled the job.
    Cancelled,
}

/// How one chat job ended, sent on the channel.
// Only tests read it until the turn driver lands (#410).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChatJobEnded {
    /// The job.
    pub(crate) job_id: String,
    /// What it ran.
    pub(crate) kind: JobKind,
    /// The chat message whose turn queued it.
    pub(crate) chat: ChatJobRef,
    /// How it ended.
    pub(crate) ending: ChatJobEnding,
}

impl ChatJobEnded {
    /// The event for `job` ending as `ending`; `None` for a job no chat turn queued.
    pub(crate) fn for_job(job: &Job, ending: ChatJobEnding) -> Option<Self> {
        Some(Self {
            job_id: job.id.clone(),
            kind: job.kind,
            chat: crate::gpu_jobs::job_chat_ref(job)?,
            ending,
        })
    }
}

/// The listeners. Each [`subscribe`] adds one; a listener that went away is dropped at the
/// next send.
static LISTENERS: Mutex<Vec<Sender<ChatJobEnded>>> = Mutex::new(Vec::new());

/// Listen for chat jobs ending from now on.
// Only tests listen until the turn driver lands (#410).
#[allow(dead_code)]
pub(crate) fn subscribe() -> Receiver<ChatJobEnded> {
    let (tx, rx) = channel();
    LISTENERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(tx);
    rx
}

/// Tell every listener that `job` ended as `ending`. Does nothing for a job no chat turn
/// queued.
pub(crate) fn job_ended(job: &Job, ending: ChatJobEnding) {
    if let Some(event) = ChatJobEnded::for_job(job, ending) {
        send(event);
    }
}

fn send(event: ChatJobEnded) {
    let mut listeners = LISTENERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    listeners.retain(|tx| tx.send(event.clone()).is_ok());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::JobStatus;

    fn job(id: &str, kind: JobKind, params: &str) -> Job {
        Job {
            id: id.into(),
            status: JobStatus::Completed,
            kind,
            params_json: params.into(),
            error: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    const MARKED: &str = r#"{"chat":{"threadId":"t1","messageId":"m1"},"blueprintId":"b"}"#;

    /// The events for `id` that `rx` has received so far (other tests may send too).
    fn received(rx: &Receiver<ChatJobEnded>, id: &str) -> Vec<ChatJobEnded> {
        rx.try_iter().filter(|e| e.job_id == id).collect()
    }

    #[test]
    fn every_listener_hears_how_a_chat_job_ended() {
        let (a, b) = (subscribe(), subscribe());
        let id = uuid::Uuid::new_v4().to_string();
        job_ended(
            &job(&id, JobKind::Generate, MARKED),
            ChatJobEnding::Cancelled,
        );

        let want = ChatJobEnded {
            job_id: id.clone(),
            kind: JobKind::Generate,
            chat: ChatJobRef {
                thread_id: "t1".into(),
                message_id: "m1".into(),
            },
            ending: ChatJobEnding::Cancelled,
        };
        assert_eq!(received(&a, &id), std::slice::from_ref(&want));
        assert_eq!(received(&b, &id), [want]);
    }

    #[test]
    fn a_job_the_image_screens_queued_sends_nothing() {
        let rx = subscribe();
        let id = uuid::Uuid::new_v4().to_string();
        job_ended(
            &job(&id, JobKind::Generate, r#"{"blueprintId":"b"}"#),
            ChatJobEnding::Failed("x".into()),
        );
        assert!(received(&rx, &id).is_empty());
    }

    #[test]
    fn a_listener_that_went_away_is_dropped() {
        drop(subscribe());
        let rx = subscribe();
        let id = uuid::Uuid::new_v4().to_string();
        job_ended(&job(&id, JobKind::Upscale, MARKED), ChatJobEnding::Paused);
        assert_eq!(received(&rx, &id).len(), 1);
    }
}
