use acacia_editor::project::{
    self, BuildCancelHandle, BuildOutcome, BuildScriptsParams, EditorProjectError,
};

pub(crate) trait ScriptBuilder: Send + Sync {
    fn run(
        &self,
        params: &BuildScriptsParams,
        cancel: &BuildCancelHandle,
    ) -> Result<BuildOutcome, EditorProjectError>;
}

pub(super) struct CommandScriptBuilder;

impl ScriptBuilder for CommandScriptBuilder {
    fn run(
        &self,
        params: &BuildScriptsParams,
        cancel: &BuildCancelHandle,
    ) -> Result<BuildOutcome, EditorProjectError> {
        project::run_build_scripts_blocking(params, cancel)
    }
}
