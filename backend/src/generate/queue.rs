//! Queue Generate jobs: plan the batch, check every job, then put them on the GPU queue. Image
//! mode's Generate and Retry queue through here, and so does Chat. Queuing never writes the
//! prompt library: only Image mode's Generate puts its prompt on the recent list, so Chat's
//! prompts stay off it.

use super::{check_before_queue, plan_batch};
use crate::blueprints;
use crate::db::Job;
use crate::gpu_jobs::{self, JobKind};
use crate::ipc::GenerateParams;
use serde_json::Value;
use std::collections::HashMap;
use tauri::AppHandle;

/// One request to queue Generate jobs.
#[derive(Debug, Clone)]
pub struct QueueGenerate {
    /// Blueprint to run.
    pub blueprint_id: String,
    /// Control values by control id, as the caller sent them.
    pub values: crate::JsonMap,
    /// How many images (jobs) to queue, from 1 to [`super::BATCH_MAX`].
    pub count: u32,
    /// Expand wildcards like `{red|blue}` in the prompt and negative prompt, one pick per job.
    /// Off, the prompts run as written.
    pub wildcards: bool,
}

/// Queue `req.count` generate jobs, each with its own seed (random for a random seed, else the
/// next seed) and, with `req.wildcards`, its own pick for each wildcard. Returns at once with
/// the queued jobs in order; the GPU worker runs them when their turn comes. A batch is queued
/// whole or not at all. Never touches the prompt library.
///
/// # Errors
/// A batch count out of range, a Blueprint whose models are not all installed, or the first
/// job the before-queue check refuses; nothing is queued then. Or the queue refused a job.
pub fn queue_generate(app: &AppHandle, req: QueueGenerate) -> Result<Vec<Job>, String> {
    queue_generate_on(app, req)
}

/// What a Blueprint has to tell the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueueBlueprint {
    /// The name the queue shows for its jobs; empty for none.
    pub name: String,
    /// How many models the Blueprint needs.
    pub model_count: u32,
    /// How many of them are installed.
    pub models_ready: u32,
}

/// What queuing needs from the app, so tests can queue into a throwaway DB.
pub(crate) trait QueueHost {
    /// The Blueprint `blueprint_id`'s name and models.
    fn blueprint(&self, blueprint_id: &str) -> Result<QueueBlueprint, String>;
    /// Refuse a job that would fail once its turn came (see [`check_before_queue`]).
    fn check(&self, blueprint_id: &str, values: &HashMap<String, Value>) -> Result<(), String>;
    /// Put one generate job on the queue.
    fn enqueue(&self, params_json: &str, label: String) -> Result<Job, String>;
}

impl QueueHost for AppHandle {
    fn blueprint(&self, blueprint_id: &str) -> Result<QueueBlueprint, String> {
        let detail = blueprints::get_detail(self, blueprint_id)?;
        Ok(QueueBlueprint {
            name: detail.name,
            model_count: detail.model_count,
            models_ready: detail.models_ready,
        })
    }

    fn check(&self, blueprint_id: &str, values: &HashMap<String, Value>) -> Result<(), String> {
        check_before_queue(self, blueprint_id, values)
    }

    fn enqueue(&self, params_json: &str, label: String) -> Result<Job, String> {
        gpu_jobs::enqueue(self, JobKind::Generate, params_json, label)
    }
}

/// [`queue_generate`] on any [`QueueHost`].
pub(crate) fn queue_generate_on(
    host: &impl QueueHost,
    req: QueueGenerate,
) -> Result<Vec<Job>, String> {
    // Resolve seed:0 → concrete seeds before the jobs are stored, so queue chips and
    // pause/resume use the seeds the runs will.
    let jobs = plan_batch(req.values.0, req.count, req.wildcards)?;

    let blueprint = host.blueprint(&req.blueprint_id)?;
    if blueprint.model_count > 0 && blueprint.models_ready < blueprint.model_count {
        return Err(format!(
            "Install blueprint models first ({}/{})",
            blueprint.models_ready, blueprint.model_count
        ));
    }
    // A bad setting or a missing LoRA or upscaler would fail only once the job's turn came.
    // Check every job before queuing any, so a batch is queued whole or not at all.
    for job in &jobs {
        host.check(&req.blueprint_id, &job.values)?;
    }

    let label = if blueprint.name.is_empty() {
        "Generate image".to_string()
    } else {
        blueprint.name
    };
    jobs.into_iter()
        .map(|job| {
            let params = GenerateParams {
                blueprint_id: req.blueprint_id.clone(),
                values: job.values.into(),
                batch: job.batch,
            }
            .to_json();
            host.enqueue(&params, label.clone())
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::db::job_tests::{shared_db_with, SharedTempDb};
    use crate::db::{Db, PromptList};
    use std::sync::Mutex;

    /// A [`QueueHost`] that queues into a throwaway DB, with every model installed and every
    /// job passing the before-queue check unless `refuse_seed` says otherwise.
    pub(crate) struct TestHost<'a> {
        pub db: &'a Mutex<Db>,
        pub models_ready: u32,
        /// The check refuses the job with this seed.
        pub refuse_seed: Option<i64>,
    }

    impl<'a> TestHost<'a> {
        pub(crate) fn new(db: &'a Mutex<Db>) -> Self {
            Self {
                db,
                models_ready: 2,
                refuse_seed: None,
            }
        }
    }

    impl QueueHost for TestHost<'_> {
        fn blueprint(&self, _: &str) -> Result<QueueBlueprint, String> {
            Ok(QueueBlueprint {
                name: "Test".into(),
                model_count: 2,
                models_ready: self.models_ready,
            })
        }

        fn check(&self, _: &str, values: &HashMap<String, Value>) -> Result<(), String> {
            let seed = values.get("seed").and_then(Value::as_i64);
            match self.refuse_seed {
                Some(refused) if seed == Some(refused) => Err(format!("refused seed {refused}")),
                _ => Ok(()),
            }
        }

        fn enqueue(&self, params_json: &str, _: String) -> Result<Job, String> {
            self.db
                .lock()
                .unwrap()
                .create_job(JobKind::Generate, params_json)
        }
    }

    /// The prompt of every job queued so far.
    pub(crate) fn queued_prompts(db: &Mutex<Db>) -> Vec<String> {
        let jobs = db.lock().unwrap().list_jobs().unwrap();
        jobs.iter()
            .map(|job| {
                let params = GenerateParams::parse(&job.params_json).unwrap();
                params.values.0["prompt"].as_str().unwrap().to_string()
            })
            .collect()
    }

    /// Every row of the prompt library, on either list.
    pub(crate) fn library(db: &Mutex<Db>) -> Vec<String> {
        let db = db.lock().unwrap();
        [PromptList::Recent, PromptList::Saved]
            .into_iter()
            .flat_map(|list| db.list_prompts(list, "", 500).unwrap())
            .map(|entry| entry.prompt)
            .collect()
    }

    fn request(prompt: &str, count: u32, wildcards: bool) -> QueueGenerate {
        let values = serde_json::from_value(serde_json::json!({
            "prompt": prompt,
            "negative": "{blurry|dark}",
            "seed": 7,
        }))
        .unwrap();
        QueueGenerate {
            blueprint_id: "b".into(),
            values,
            count,
            wildcards,
        }
    }

    fn empty_db() -> SharedTempDb {
        shared_db_with(&[]).0
    }

    #[test]
    fn without_wildcards_the_jobs_keep_the_prompt_as_written() {
        let t = empty_db();
        let jobs =
            queue_generate_on(&TestHost::new(&t.db), request("a {a|b} fox", 3, false)).unwrap();
        assert_eq!(jobs.len(), 3);
        assert_eq!(queued_prompts(&t.db), vec!["a {a|b} fox"; 3]);
        let params = GenerateParams::parse(&jobs[0].params_json).unwrap();
        assert_eq!(params.values.0["negative"], "{blurry|dark}");
    }

    #[test]
    fn queuing_never_touches_the_prompt_library() {
        let t = empty_db();
        t.db.lock().unwrap().record_prompt("kept", "").unwrap();
        for wildcards in [false, true] {
            queue_generate_on(
                &TestHost::new(&t.db),
                request("a {red|blue} fox", 2, wildcards),
            )
            .unwrap();
        }
        assert_eq!(queued_prompts(&t.db).len(), 4);
        // Only the row that was there before: nothing added, nothing moved or removed.
        assert_eq!(library(&t.db), vec!["kept"]);
    }

    #[test]
    fn a_batch_is_queued_whole_or_not_at_all() {
        let t = empty_db();
        // Seeds 7 to 14: the first seven jobs pass the check and the last is refused, so
        // none of the eight is queued.
        let host = TestHost {
            refuse_seed: Some(14),
            ..TestHost::new(&t.db)
        };
        let err = queue_generate_on(&host, request("a fox", 8, true)).unwrap_err();
        assert_eq!(err, "refused seed 14");
        assert!(queued_prompts(&t.db).is_empty());

        let missing = TestHost {
            models_ready: 1,
            ..TestHost::new(&t.db)
        };
        let err = queue_generate_on(&missing, request("a fox", 1, true)).unwrap_err();
        assert_eq!(err, "Install blueprint models first (1/2)");
        assert!(queued_prompts(&t.db).is_empty());
    }
}
