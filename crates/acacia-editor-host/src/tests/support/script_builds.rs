//! A stand-in for the compiler of the project's scripts.

use std::sync::{Arc, Mutex};

use acacia_asset::RuntimeRole;
use acacia_editor::project::{
    BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError, EditorScriptMetadata,
};

use crate::background_work::BackgroundWorkCoordinator;
use crate::builds::ScriptBuilder;

/// Script builds that compile nothing and end at once. They keep the half of
/// each role the editor asked for, and whether with its Rust scripts.
#[derive(Default)]
pub struct ScriptBuilds {
    halves: Mutex<Vec<(RuntimeRole, bool)>>,
    failing: Mutex<Option<RuntimeRole>>,
}

impl ScriptBuilds {
    /// Take the place of the compiler in `background`.
    pub fn of(background: &BackgroundWorkCoordinator) -> Arc<Self> {
        let builds = Arc::new(Self::default());
        background.set_script_builder(builds.clone());
        builds
    }

    /// Fail the half of `role` from now on, or of no role.
    pub fn fail(&self, role: Option<RuntimeRole>) {
        *self.failing.lock().unwrap() = role;
    }

    /// The halves asked for since the last call, those of the build that runs
    /// included.
    pub fn take(&self, background: &BackgroundWorkCoordinator) -> Vec<(RuntimeRole, bool)> {
        background.join_script_worker();
        std::mem::take(&mut self.halves.lock().unwrap())
    }
}

impl ScriptBuilder for ScriptBuilds {
    fn run(
        &self,
        params: &BuildScriptsParams,
        _: &BuildCancelHandle,
        native_changed: bool,
        _: &mut dyn FnMut(acacia_editor::project::ScriptBuildProgress<'_>),
    ) -> Result<BuildOutcome, EditorProjectError> {
        self.halves.lock().unwrap().push((params.role, native_changed));
        if *self.failing.lock().unwrap() == Some(params.role) {
            let error = EditorProjectError::DotnetBuildFailed("fixture compile error".into());
            return Err(match params.role {
                RuntimeRole::Client => error,
                RuntimeRole::Server => EditorProjectError::ServerBuildFailed(Box::new(error)),
            });
        }
        Ok(BuildOutcome {
            output_dir: params.project_dir.join("fixture-scripts"),
            editor_metadata: (!params.role.is_server()).then(|| EditorScriptMetadata {
                behaviors: Vec::new(),
                reference_metadata: acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(
                    &Default::default(),
                ),
                descriptor_warning: None,
                descriptor_level: None,
            }),
            info_message: "Built scripts".into(),
            script_assembly_path: None,
        })
    }
}
