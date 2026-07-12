use super::{
    project, EditorCommandErrorKind, EditorCommandResult, EditorProjectError, EditorRefreshHint,
    EditorService,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScriptReloadState {
    #[default]
    Idle,
    Building,
    ReloadPending,
    Reloading,
    ReloadFailed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScriptChangePolicy {
    #[default]
    ReloadAndContinue,
    ReloadAfterPlay,
    StopPlayAndReload,
}

impl EditorService {
    pub fn script_reload_state(&self) -> ScriptReloadState {
        self.script_reload_state
    }

    pub fn set_script_reload_state(&mut self, state: ScriptReloadState) {
        self.script_reload_state = state;
    }

    pub fn script_change_policy(&self) -> ScriptChangePolicy {
        self.script_change_policy
    }

    pub fn set_script_change_policy(&mut self, policy: ScriptChangePolicy) {
        self.script_change_policy = policy;
    }

    pub fn lock_script_reload(&mut self) {
        self.script_reload_lock_count = self.script_reload_lock_count.saturating_add(1);
    }

    pub fn unlock_script_reload(&mut self) -> bool {
        if self.script_reload_lock_count == 0 {
            return false;
        }
        self.script_reload_lock_count -= 1;
        true
    }

    pub fn script_reload_locked(&self) -> bool {
        self.script_reload_lock_count > 0
    }

    pub fn create_script_asset(&mut self, script_name: &str) -> EditorCommandResult {
        let result = project::create_project_script_asset(&mut self.state, script_name);
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Created C# script {script_name}."),
                "scripting",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Err(err) => self.report_project_error("Script create failed", "scripting", err),
        }
    }

    pub fn build_scripts(&mut self) -> EditorCommandResult {
        // Synchronous build is not user-cancellable: pass a fresh, never-tripped
        // handle so it runs to completion exactly as before.
        let cancel = project::BuildCancelHandle::new();
        self.script_reload_state = ScriptReloadState::Building;
        let result = project::prepare_build_scripts_params(self.state.project_path())
            .and_then(|params| project::run_build_scripts_blocking(&params, &cancel));
        self.apply_script_build_result(result)
    }

    /// Apply a (possibly off-thread) script-build result back into editor state,
    /// returning the same command result the synchronous [`Self::build_scripts`]
    /// always produced. On success this mirrors the old in-line build body:
    /// reports the info line, installs the discovered behavior manifest, and marks
    /// scripts saved; on failure it reports the error to the console. Lives on the
    /// service (not a free function) so `state` stays private while the background
    /// job thread hands its [`project::BuildOutcome`] here for application.
    pub fn apply_script_build_result(
        &mut self,
        result: Result<project::BuildOutcome, EditorProjectError>,
    ) -> EditorCommandResult {
        match result {
            Ok(outcome) => {
                self.script_reload_state = ScriptReloadState::Idle;
                self.state.report_info(outcome.info_message, "scripting");
                // The build succeeded but may have produced no usable script-field
                // descriptors; surface that as a warning so scripts that show
                // header-only inspectors are explained rather than silent.
                if let Some(warning) = outcome.descriptor_warning {
                    self.state.report_warn(warning, "scripting");
                }
                self.state
                    .set_reference_editor_metadata(outcome.reference_metadata);
                self.state
                    .set_script_behavior_manifest(outcome.behaviors, None);
                if let Err(error) = self.state.validate_and_sweep_reference_graphs() {
                    let message = format!("Script metadata refresh blocked: {error}");
                    self.state.report_error(&message, "scripting");
                    return EditorCommandResult::failed(
                        message,
                        "scripting",
                        EditorCommandErrorKind::State,
                        vec![EditorRefreshHint::Console, EditorRefreshHint::World],
                    );
                }
                self.state.mark_scripts_saved();
                // The build also (re)wrote data_manifest.json, so reload asset
                // entries to pick up the freshly harvested data-asset schemas into
                // their inspector rows. Best-effort: a refresh failure must not mask
                // the successful build, but it is reported so the user can act.
                let mut hints = vec![EditorRefreshHint::Console];
                if project::refresh_project_assets_after_script_build(&mut self.state).is_ok() {
                    hints.push(EditorRefreshHint::Assets);
                }
                EditorCommandResult::succeeded("C# scripts built.", "scripting", hints)
            }
            Err(err) => {
                self.script_reload_state = ScriptReloadState::ReloadFailed;
                self.report_project_error("Script build failed", "scripting", err)
            }
        }
    }

    pub fn attach_script_to_selected_node(&mut self, script_name: &str) -> EditorCommandResult {
        let result = self.state.attach_script_to_selected_node(script_name);
        self.script_command_result(result, format!("Attached script {script_name}."))
    }

    pub fn attach_script_to_node(
        &mut self,
        node_id: &str,
        script_name: &str,
    ) -> EditorCommandResult {
        let result = self.state.attach_script_to_node(node_id, script_name);
        self.script_command_result(result, format!("Attached script {script_name}."))
    }

    pub fn detach_script_from_node(
        &mut self,
        node_id: &str,
        script_name: &str,
    ) -> EditorCommandResult {
        let result = self.state.detach_script_from_node(node_id, script_name);
        self.script_command_result(result, format!("Detached script {script_name}."))
    }

    pub fn set_script_enabled_on_node(
        &mut self,
        node_id: &str,
        script_name: &str,
        enabled: bool,
    ) -> EditorCommandResult {
        let result = self
            .state
            .set_script_enabled_on_node(node_id, script_name, enabled);
        self.script_command_result(
            result,
            if enabled {
                format!("Enabled script {script_name}.")
            } else {
                format!("Disabled script {script_name}.")
            },
        )
    }

    /// Script assets (`.cs`) that can still be attached to the given node.
    pub fn attachable_scripts(&self, node_id: &str) -> Vec<String> {
        self.state.attachable_scripts(node_id)
    }

    fn script_command_result(
        &mut self,
        result: Result<(), crate::state::EditorStateError>,
        success_message: String,
    ) -> EditorCommandResult {
        match result {
            Ok(()) => EditorCommandResult::succeeded(
                success_message,
                "scripting",
                vec![
                    EditorRefreshHint::World,
                    EditorRefreshHint::Inspector,
                    EditorRefreshHint::Console,
                    EditorRefreshHint::History,
                ],
            ),
            Err(err) => {
                let message = format!("Script command failed: {err}");
                self.state.report_error(&message, "scripting");
                EditorCommandResult::failed(
                    message,
                    "scripting",
                    EditorCommandErrorKind::State,
                    vec![EditorRefreshHint::Console],
                )
            }
        }
    }
}
