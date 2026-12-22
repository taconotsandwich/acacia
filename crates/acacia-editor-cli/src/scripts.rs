//! The script build as a project's own work, without an editor session.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use acacia_editor::project::{self, BuildCancelHandle};

use crate::error::EditorCliError;

/// What a script build produced, for a caller that has no editor to apply it to.
#[derive(Debug, PartialEq)]
pub struct ScriptBuild {
    pub message: String,
    pub output_dir: Option<PathBuf>,
    pub script_assembly: Option<PathBuf>,
    pub behaviors: Vec<String>,
    pub descriptor_warning: Option<String>,
}

/// Build the scripts of the project at `project`, reporting each long stage to
/// `on_stage` as it starts. The build, and the `dotnet` it waits for, stop once
/// `cancellation` is set. A project with no scripts to build answers so, and
/// builds nothing.
pub fn build_project_scripts(
    project: &Path,
    cancellation: &Arc<AtomicBool>,
    on_stage: impl FnMut(&str),
) -> Result<ScriptBuild, EditorCliError> {
    if !project::project_builds_scripts(project)? {
        return Ok(ScriptBuild {
            message: project::NO_SCRIPT_BUILD_MESSAGE.to_owned(),
            output_dir: None,
            script_assembly: None,
            behaviors: Vec::new(),
            descriptor_warning: None,
        });
    }
    let params = project::prepare_build_scripts_params(&project.to_string_lossy())?;
    let cancel = BuildCancelHandle::with_flag(Arc::clone(cancellation));
    let outcome = project::run_build_scripts_blocking(&params, &cancel, on_stage)?;
    Ok(ScriptBuild {
        message: outcome.info_message,
        output_dir: Some(outcome.output_dir),
        script_assembly: outcome.script_assembly_path,
        behaviors: outcome
            .behaviors
            .into_iter()
            .map(|behavior| behavior.full_name)
            .collect(),
        descriptor_warning: outcome.descriptor_warning,
    })
}
