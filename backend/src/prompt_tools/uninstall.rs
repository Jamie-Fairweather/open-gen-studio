//! Uninstall one Prompt Tools model: its one file, under [`crate::model_uninstall`]'s rules.
//! The other model, when installed, stays and keeps working.

use tauri::AppHandle;

use crate::blueprints::UninstallSummary;
use crate::model_uninstall::{self, Target};

use super::models::PromptToolsModelId;

/// Remove `model`'s file unless something else needs it. The tools then use the other
/// model when it is installed, or read "not installed", and Install brings it back.
///
/// # Errors
/// While the data folder moves, a queued Prompt Tools job runs this model, or its download
/// won't stop (see [`model_uninstall::uninstall`]).
pub fn uninstall(app: &AppHandle, model: PromptToolsModelId) -> Result<UninstallSummary, String> {
    model_uninstall::uninstall(
        app,
        Target::PromptTools(model),
        model.name(),
        &[model.rel_path()],
    )
}
