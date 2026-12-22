//! A project's scripts, created and built without an editor session.

use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use acacia_editor::project::{self, BuildCancelHandle, ScriptBuildReport};

use crate::error::EditorCliError;

/// Create a script called `name` in the project at `project`, and answer its
/// path there. The next import registers its asset.
pub fn create_project_script(project: &Path, name: &str) -> Result<String, EditorCliError> {
    Ok(project::write_project_script(project, name)?)
}

/// Build the scripts of the project at `project`, reporting each long stage to
/// `on_stage` as it starts. The build, and the `dotnet` it waits for, stop once
/// `cancellation` is set. A project with no scripts to build answers so, and
/// builds nothing.
pub fn build_project_scripts(
    project: &Path,
    cancellation: &Arc<AtomicBool>,
    on_stage: impl FnMut(&str),
) -> Result<ScriptBuildReport, EditorCliError> {
    if !project::project_builds_scripts(project)? {
        return Ok(ScriptBuildReport::nothing_to_build());
    }
    let params = project::prepare_build_scripts_params(&project.to_string_lossy())?;
    let cancel = BuildCancelHandle::with_flag(Arc::clone(cancellation));
    let outcome = project::run_build_scripts_blocking(&params, &cancel, on_stage)?;
    Ok(ScriptBuildReport::from(&outcome))
}
