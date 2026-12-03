use crate::comfy::ProcessState;
use crate::db::Db;
use crate::job_workers::JobWorkers;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub db: Mutex<Db>,
    pub processes: Mutex<ProcessState>,
    /// Job ids the user asked to cancel.
    pub cancelled_jobs: Mutex<HashSet<String>>,
    /// Job ids the user asked to pause (also appear in cancelled_jobs to stop workers).
    pub paused_jobs: Mutex<HashSet<String>>,
    /// Generate and Prompt Tools jobs with a live worker thread (DB rows alone can lie after
    /// a panic).
    pub job_workers: Arc<JobWorkers>,
}
