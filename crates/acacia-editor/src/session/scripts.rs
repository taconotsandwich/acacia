use super::{
    EditorCommandErrorKind, EditorCommandResult, EditorJobKind, EditorJobStatus, EditorProjectError, EditorRefreshHint,
    EditorSession, project,
};
use crate::state::ConsoleLevel;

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

#[derive(Debug, Default)]
pub(super) struct ScriptDomain {
    reload_state: ScriptReloadState,
    change_policy: ScriptChangePolicy,
    reload_lock_count: u32,
    descriptor_report: Option<(ConsoleLevel, String)>,
}

impl ScriptDomain {
    fn reload_state(&self) -> ScriptReloadState {
        self.reload_state
    }

    fn set_reload_state(&mut self, state: ScriptReloadState) {
        self.reload_state = state;
    }

    fn change_policy(&self) -> ScriptChangePolicy {
        self.change_policy
    }

    fn set_change_policy(&mut self, policy: ScriptChangePolicy) {
        self.change_policy = policy;
    }

    fn lock_reload(&mut self) {
        self.reload_lock_count = self.reload_lock_count.saturating_add(1);
    }

    fn unlock_reload(&mut self) -> bool {
        if self.reload_lock_count == 0 {
            return false;
        }
        self.reload_lock_count -= 1;
        true
    }

    fn reload_locked(&self) -> bool {
        self.reload_lock_count > 0
    }

    pub(super) fn reset_project(&mut self) {
        self.reload_state = ScriptReloadState::Idle;
        self.reload_lock_count = 0;
        self.descriptor_report = None;
    }
}

impl EditorSession {
    pub fn script_auto_refresh_enabled(&self) -> bool {
        crate::editor_preferences::auto_refresh(&self.workspace.state)
    }

    pub fn script_reload_state(&self) -> ScriptReloadState {
        self.scripts.reload_state()
    }

    pub fn set_script_reload_state(&mut self, state: ScriptReloadState) {
        self.scripts.set_reload_state(state);
        self.flush_pending_script_descriptor_status();
    }

    pub fn script_change_policy(&self) -> ScriptChangePolicy {
        self.scripts.change_policy()
    }

    pub fn set_script_change_policy(&mut self, policy: ScriptChangePolicy) {
        self.scripts.set_change_policy(policy);
    }

    pub fn lock_script_reload(&mut self) {
        self.scripts.lock_reload();
    }

    pub fn unlock_script_reload(&mut self) -> bool {
        self.scripts.unlock_reload()
    }

    pub fn script_reload_locked(&self) -> bool {
        self.scripts.reload_locked()
    }

    /// Create a script from the project template as one undo step, answering
    /// its path in the project.
    pub fn create_script_asset(&mut self, script_name: &str) -> (EditorCommandResult, Option<String>) {
        let created = self
            .edit_context()
            .project(|service, state| project::create_project_script_asset(service, state, script_name));
        self.edit_context().commit_with(
            created,
            "scripting",
            &[
                EditorRefreshHint::Assets,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
            |_, path| {
                (
                    format!("Created C# script {path}."),
                    format!("{path} is already there."),
                )
            },
            |_, _| {},
            |session, err| session.report_project_error("Script create failed", "scripting", err),
        )
    }

    pub fn build_scripts(&mut self) -> EditorCommandResult {
        // Synchronous build is not user-cancellable: pass a fresh, never-tripped
        // handle so it runs to completion exactly as before.
        let cancel = project::BuildCancelHandle::new();
        self.scripts.set_reload_state(ScriptReloadState::Building);
        let state = &mut self.workspace.state;
        let result = project::prepare_build_scripts_params(state.project_path()).and_then(|params| {
            project::run_build_scripts_blocking(&params, &cancel, |progress| {
                if let project::ScriptBuildProgress::Warning(warning) = progress {
                    state.report_warn(warning, "scripting");
                }
            })
        });
        self.apply_script_build_result(result)
    }

    /// Apply a (possibly off-thread) script-build result back into editor state,
    /// returning the same command result the synchronous [`Self::build_scripts`]
    /// always produced. On success this mirrors the old in-line build body:
    /// reports the info line, installs the discovered behavior manifest, and marks
    /// scripts saved; on failure it reports the error to the console. A server's
    /// build, whichever way it ended, only reports: the scripts the editor holds
    /// and their reload state are a client's. Lives on the
    /// session (not a free function) so `state` stays private while the background
    /// job thread hands its [`project::BuildOutcome`] here for application.
    pub fn apply_script_build_result(
        &mut self,
        result: Result<project::BuildOutcome, EditorProjectError>,
    ) -> EditorCommandResult {
        match result {
            Ok(outcome) => {
                self.workspace.state.report_info(outcome.info_message, "scripting");
                let Some(metadata) = outcome.editor_metadata else {
                    return EditorCommandResult::succeeded(
                        "The server's C# scripts built.",
                        "scripting",
                        vec![EditorRefreshHint::Console],
                    );
                };
                self.scripts.set_reload_state(ScriptReloadState::Idle);
                let descriptor_level = metadata.descriptor_level;
                let descriptor_message = metadata.descriptor_warning;
                self.workspace
                    .state
                    .set_reference_editor_metadata(metadata.reference_metadata);
                self.workspace
                    .state
                    .set_script_behavior_manifest(metadata.behaviors, None);
                if let Err(error) = self.workspace.state.validate_and_sweep_reference_graphs() {
                    let message = format!("Script metadata refresh blocked: {error}");
                    self.workspace.state.report_error(&message, "scripting");
                    return EditorCommandResult::failed(
                        message,
                        "scripting",
                        EditorCommandErrorKind::State,
                        vec![EditorRefreshHint::Console, EditorRefreshHint::World],
                    );
                }
                self.workspace.state.mark_scripts_saved();
                // The build also (re)wrote data_manifest.json, so reload asset
                // entries to pick up the freshly harvested data-asset schemas into
                // their inspector rows. Best-effort: a refresh failure must not mask
                // the successful build, but it is reported so the user can act.
                let mut hints = vec![EditorRefreshHint::Console];
                if let Ok(service) = self.project_import_service() {
                    let rows = self.previewed_asset_rows();
                    let replays_from = self.workspace.asset_replays_from();
                    match project::refresh_project_assets_after_script_build(
                        &service,
                        &mut self.workspace.state,
                        replays_from.as_ref(),
                    ) {
                        Ok(()) => {
                            self.previews_rows_changed(rows);
                            hints.push(EditorRefreshHint::Assets);
                        }
                        Err(error) => self
                            .workspace
                            .state
                            .report_error(format!("Asset refresh after script build failed: {error}"), "assets"),
                    }
                }
                let result = EditorCommandResult::succeeded("C# scripts built.", "scripting", hints);
                self.report_script_descriptor_status(descriptor_level, descriptor_message.as_deref());
                result
            }
            Err(err) => {
                if !matches!(err, EditorProjectError::ServerBuildFailed(_)) {
                    self.scripts.set_reload_state(ScriptReloadState::ReloadFailed);
                }
                self.report_project_error("Script build failed", "scripting", err)
            }
        }
    }

    fn script_build_in_flight(&self) -> bool {
        self.scripts.reload_state() == ScriptReloadState::Building
            || self.jobs().iter().any(|job| {
                job.kind == EditorJobKind::BuildScripts
                    && matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running)
            })
    }

    pub(crate) fn report_script_descriptor_status(&mut self, level: Option<ConsoleLevel>, message: Option<&str>) {
        self.scripts.descriptor_report = level.zip(message.map(str::to_string));
        self.flush_pending_script_descriptor_status();
    }

    pub(crate) fn flush_pending_script_descriptor_status(&mut self) {
        if self.script_build_in_flight() {
            return;
        }
        if let Some((level, message)) = self.scripts.descriptor_report.take() {
            project::BuildOutcome::report_descriptor_status(&mut self.workspace.state, Some(level), Some(&message));
        }
    }

    /// Re-read the project's native (Rust) behaviour manifest and install it,
    /// leaving the C# half of the attach list alone.
    ///
    /// Hosts call this once the manifest on disk has been refreshed from freshly
    /// built plugin dylibs. A load failure degrades to a console warning and an
    /// empty native list, exactly as opening the project does - a broken native
    /// manifest must not take the C# scripts down with it.
    pub fn reload_native_script_behaviors(&mut self) -> EditorCommandResult {
        let project_dir = std::path::PathBuf::from(self.workspace.state.project_path());
        let behaviors = match project::load_native_script_behaviors(&project_dir) {
            Ok(behaviors) => behaviors,
            Err(err) => {
                self.workspace.state.report_warn(err.to_string(), "scripting");
                Vec::new()
            }
        };
        self.workspace.state.set_native_script_behaviors(behaviors);
        if let Err(error) = self.workspace.state.validate_and_sweep_reference_graphs() {
            let message = format!("Script metadata refresh blocked: {error}");
            self.workspace.state.report_error(&message, "scripting");
            return EditorCommandResult::failed(
                message,
                "scripting",
                EditorCommandErrorKind::State,
                vec![EditorRefreshHint::Console, EditorRefreshHint::World],
            );
        }
        EditorCommandResult::succeeded(
            "Rust script behaviors refreshed.",
            "scripting",
            vec![
                EditorRefreshHint::Console,
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
            ],
        )
    }

    pub fn attach_script_to_selected_node(&mut self, script_name: &str) -> EditorCommandResult {
        self.commit_through_component_editors(None, |session| {
            let result = session.workspace.state.attach_script_to_selected_node(script_name);
            session.script_command_result(result, format!("Attached script {script_name}."))
        })
    }

    pub fn attach_script_to_node(&mut self, node_id: &str, script_name: &str) -> EditorCommandResult {
        self.commit_through_component_editors(None, |session| {
            let result = session.workspace.state.attach_script_to_node(node_id, script_name);
            session.script_command_result(result, format!("Attached script {script_name}."))
        })
    }

    pub fn detach_script_from_node(&mut self, node_id: &str, script_name: &str) -> EditorCommandResult {
        let result = self.workspace.state.detach_script_from_node(node_id, script_name);
        self.script_command_result(result, format!("Detached script {script_name}."))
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
                self.workspace.state.report_error(&message, "scripting");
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
