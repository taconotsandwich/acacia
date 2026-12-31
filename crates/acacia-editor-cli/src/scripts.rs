//! A project's scripts, created and built without an editor session.

use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use acacia_editor::project::{self, BuildCancelHandle, ScriptBuildProgress, ScriptBuildReport};

use crate::error::EditorCliError;

/// Create a script called `name` in the project at `project`, and answer its
/// path there. The next import registers its asset.
pub fn create_project_script(project: &Path, name: &str) -> Result<String, EditorCliError> {
    Ok(project::write_project_script(project, name)?)
}

/// Build the scripts of the project at `project`, reporting to `on_line` each
/// long stage as it starts and each warning, after `warning: `, as the build
/// meets it. The build, and the `dotnet` it waits for, stop once
/// `cancellation` is set. A project with no scripts to build answers so, and
/// builds nothing.
pub fn build_project_scripts(
    project: &Path,
    cancellation: &Arc<AtomicBool>,
    mut on_line: impl FnMut(&str),
) -> Result<ScriptBuildReport, EditorCliError> {
    if !project::project_builds_scripts(project)? {
        return Ok(ScriptBuildReport::nothing_to_build());
    }
    let params = project::prepare_build_scripts_params(&project.to_string_lossy())?;
    let cancel = BuildCancelHandle::with_flag(Arc::clone(cancellation));
    let outcome = project::run_build_scripts_blocking(&params, &cancel, |progress| match progress {
        ScriptBuildProgress::Stage(stage) => on_line(stage),
        ScriptBuildProgress::Warning(warning) => on_line(&format!("warning: {warning}")),
    })?;
    Ok(ScriptBuildReport::from(&outcome))
}
