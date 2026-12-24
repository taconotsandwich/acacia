use super::workers::failure_of;
use acacia_asset::RuntimeRole;
use acacia_editor::project::{
    self, BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError, EditorScriptMetadata,
};

pub(crate) trait ScriptBuilder: Send + Sync {
    /// Build the project's scripts for the role of `params`, reporting each
    /// long stage to `on_stage` as it starts. `native_changed` builds the
    /// role's Rust scripts first.
    fn run(
        &self,
        params: &BuildScriptsParams,
        cancel: &BuildCancelHandle,
        native_changed: bool,
        on_stage: &mut dyn FnMut(&str),
    ) -> Result<BuildOutcome, EditorProjectError>;
}

pub(super) struct CommandScriptBuilder;

impl ScriptBuilder for CommandScriptBuilder {
    fn run(
        &self,
        params: &BuildScriptsParams,
        cancel: &BuildCancelHandle,
        native_changed: bool,
        on_stage: &mut dyn FnMut(&str),
    ) -> Result<BuildOutcome, EditorProjectError> {
        if native_changed {
            let built = build_rust_scripts(params, cancel).map_err(|error| match error {
                EditorProjectError::BuildCancelled => error,
                error => failure_of(params.role, error),
            })?;
            if let Some(outcome) = built {
                return Ok(outcome);
            }
        }
        project::run_build_scripts_blocking(params, cancel, on_stage)
    }
}

/// Build the Rust scripts of the role of `params`. They are the whole outcome
/// of a role with no other scripts.
fn build_rust_scripts(
    params: &BuildScriptsParams,
    cancel: &BuildCancelHandle,
) -> Result<Option<BuildOutcome>, EditorProjectError> {
    let BuildScriptsParams { project_dir, role } = params;
    let manifest = acacia_project::manifest::ProjectManifest::load(project_dir)?;
    acacia_project::native_plugins::build_runtime_plugins(project_dir, &manifest, *role, &|| cancel.is_cancelled())
        .map_err(|error| {
            if cancel.is_cancelled() {
                EditorProjectError::BuildCancelled
            } else {
                EditorProjectError::RustScriptBuildFailed(error.to_string())
            }
        })?;
    let (more_scripts, info_message) = match role {
        RuntimeRole::Client => (project::project_builds_scripts(project_dir)?, "Rust scripts built."),
        RuntimeRole::Server => (
            project::project_builds_server_scripts(project_dir)?,
            "The server's Rust scripts built.",
        ),
    };
    Ok((!more_scripts).then(|| BuildOutcome {
        output_dir: acacia_project::native_plugins::play_image::role_image_root(project_dir, *role),
        editor_metadata: (!role.is_server()).then(|| EditorScriptMetadata {
            behaviors: Vec::new(),
            reference_metadata: acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(
                &Default::default(),
            ),
            descriptor_warning: None,
            descriptor_level: None,
        }),
        info_message: info_message.into(),
        script_assembly_path: None,
    }))
}

#[cfg(test)]
#[path = "../tests/builds/script_builder.rs"]
mod tests;
