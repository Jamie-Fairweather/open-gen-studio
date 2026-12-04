use crate::comfy::ProcessState;
use crate::db::Db;
use std::sync::Mutex;

/// Shared app state. GPU job status lives only in the DB (see `gpu_jobs`).
pub struct AppState {
    pub db: Mutex<Db>,
    pub processes: Mutex<ProcessState>,
}
