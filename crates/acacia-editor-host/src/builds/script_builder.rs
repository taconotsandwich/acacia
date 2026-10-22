use acacia_editor::project::{
    self, BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError,
};

pub(crate) trait ScriptBuilder: Send + Sync {
    fn run(
        &self,
        params: &BuildScriptsParams,
        cancel: &BuildCancelHandle,
        native_changed: bool,
    ) -> Result<BuildOutcome, EditorProjectError>;
}

pub(super) struct CommandScriptBuilder;

impl ScriptBuilder for CommandScriptBuilder {
    fn run(
        &self,
        params: &BuildScriptsParams,
        cancel: &BuildCancelHandle,
        native_changed: bool,
    ) -> Result<BuildOutcome, EditorProjectError> {
        if native_changed {
            let manifest = acacia_project::manifest::ProjectManifest::load(&params.project_dir)?;
            acacia_project::native_plugins::build_runtime_plugins(
                &params.project_dir,
                &manifest,
                &|| cancel.is_cancelled(),
            )
            .map_err(|error| {
                if cancel.is_cancelled() {
                    EditorProjectError::BuildCancelled
                } else {
                    EditorProjectError::RustScriptBuildFailed(error.to_string())
                }
            })?;
            if !project::project_builds_scripts(&params.project_dir)? {
                return Ok(BuildOutcome {
                    output_dir: acacia_project::native_plugins::play_image::image_root(
                        &params.project_dir,
                    ),
                    behaviors: Vec::new(),
                    reference_metadata:
                        acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(
                            &Default::default(),
                        ),
                    info_message: "Rust scripts built.".into(),
                    descriptor_warning: None,
                    descriptor_level: None,
                    script_assembly_path: None,
                });
            }
        }
        project::run_build_scripts_blocking(params, cancel)
    }
}
