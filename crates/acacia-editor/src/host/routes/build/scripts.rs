use crate::session::EditorSession;
use crate::{
    host::{
        command_response, object, parse_script_change_policy, script_change_policy_label,
        script_reload_result_value, script_reload_state_label,
    },
    play::ScriptReloadResult,
    session::{
        EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, ScriptChangePolicy,
        ScriptReloadState,
    },
    state::{ConsoleEntry, ConsoleLevel},
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

impl EditorSession {
    fn apply_script_build_result_with_reload(
        &mut self,
        result: Result<crate::project::BuildOutcome, crate::project::EditorProjectError>,
    ) -> EditorCommandResult {
        let build_result = self.apply_script_build_result(result);
        if build_result.status == EditorCommandStatus::Failed {
            return build_result;
        }

        if !self.active_play_has_scripts() {
            self.set_script_reload_state(ScriptReloadState::Idle);
            return build_result;
        }

        if self.script_reload_locked() {
            self.set_script_reload_state(ScriptReloadState::ReloadPending);
            self.emit_script_reload_hook(
                "script reload pending",
                "Script reload is locked; reload remains pending.",
                ConsoleLevel::Warn,
            );
            return self.merge_script_reload_message(
                build_result,
                "Script reload pending because reload is locked.",
            );
        }

        match self.script_change_policy() {
            ScriptChangePolicy::ReloadAndContinue => {
                match self.reload_active_play_scripts_with_hooks() {
                    Ok(reload) => self.merge_script_reload_message(build_result, &reload.message),
                    Err(message) => EditorCommandResult::failed(
                        format!("C# scripts built, but script reload failed: {message}"),
                        "scripting",
                        EditorCommandErrorKind::State,
                        vec![
                            crate::session::EditorRefreshHint::Console,
                            crate::session::EditorRefreshHint::Project,
                            crate::session::EditorRefreshHint::Jobs,
                        ],
                    ),
                }
            }
            ScriptChangePolicy::ReloadAfterPlay => {
                self.set_script_reload_state(ScriptReloadState::ReloadPending);
                self.emit_script_reload_hook(
                    "script reload pending",
                    "Script reload deferred until play mode exits.",
                    ConsoleLevel::Info,
                );
                self.merge_script_reload_message(
                    build_result,
                    "Script reload pending until play mode exits.",
                )
            }
            ScriptChangePolicy::StopPlayAndReload => {
                let exit_result = self.stop_play_for_script_reload();
                match exit_result {
                    Ok(()) => {
                        self.set_script_reload_state(ScriptReloadState::Idle);
                        self.emit_script_reload_hook(
                            "script reload after stop",
                            "Stopped play mode; rebuilt scripts will load on the next play session.",
                            ConsoleLevel::Info,
                        );
                        self.merge_script_reload_message(
                            build_result,
                            "Stopped play mode; rebuilt scripts will load on next play.",
                        )
                    }
                    Err(err) => {
                        self.set_script_reload_state(ScriptReloadState::ReloadFailed);
                        self.emit_script_reload_hook(
                            "script reload failed",
                            format!("StopPlayAndReload failed: {err}"),
                            ConsoleLevel::Error,
                        );
                        EditorCommandResult::failed(
                            format!("C# scripts built, but stopping play failed: {err}"),
                            "scripting",
                            EditorCommandErrorKind::State,
                            vec![
                                crate::session::EditorRefreshHint::Console,
                                crate::session::EditorRefreshHint::Project,
                                crate::session::EditorRefreshHint::Jobs,
                            ],
                        )
                    }
                }
            }
        }
    }

    fn reload_active_play_scripts_with_hooks(&mut self) -> Result<ScriptReloadResult, String> {
        if self.script_reload_locked() {
            self.set_script_reload_state(ScriptReloadState::ReloadPending);
            return Err("script reload is locked".to_string());
        }
        if !self.play_backend_active() {
            self.set_script_reload_state(ScriptReloadState::Idle);
            return Err("no play session is active".to_string());
        }
        if !self.active_play_has_scripts() {
            self.set_script_reload_state(ScriptReloadState::Idle);
            return Err("the active play session has no loaded managed scripts".to_string());
        }

        self.set_script_reload_state(ScriptReloadState::Reloading);
        self.emit_script_reload_hook(
            "before script reload",
            "Before script reload.",
            ConsoleLevel::Info,
        );
        let outcome = self.reload_active_play_scripts();
        match outcome {
            Ok(result) => {
                self.set_script_reload_state(ScriptReloadState::Idle);
                self.emit_script_reload_hook(
                    "after script reload",
                    result.message.clone(),
                    ConsoleLevel::Info,
                );
                Ok(result)
            }
            Err(err) => {
                let message = err.to_string();
                self.set_script_reload_state(ScriptReloadState::ReloadFailed);
                self.emit_script_reload_hook(
                    "script reload failed",
                    message.clone(),
                    ConsoleLevel::Error,
                );
                Err(message)
            }
        }
    }

    fn merge_script_reload_message(
        &self,
        mut result: EditorCommandResult,
        reload_message: &str,
    ) -> EditorCommandResult {
        result.message = format!("{} {reload_message}", result.message);
        for hint in [
            crate::session::EditorRefreshHint::Console,
            crate::session::EditorRefreshHint::Project,
            crate::session::EditorRefreshHint::Inspector,
        ] {
            if !result.refresh_hints.contains(&hint) {
                result.refresh_hints.push(hint);
            }
        }
        result
    }

    fn emit_script_reload_hook(
        &mut self,
        hook: impl Into<String>,
        message: impl Into<String>,
        level: ConsoleLevel,
    ) {
        self.push_console_entry(ConsoleEntry {
            level,
            message: message.into(),
            source: hook.into(),
        });
    }

    pub(super) fn scripting_reload_state_route(&self) -> EditorHostResponse {
        EditorHostResponse::success(Some(object([
            (
                "state",
                script_reload_state_label(self.script_reload_state()).into(),
            ),
            (
                "policy",
                script_change_policy_label(self.script_change_policy()).into(),
            ),
            ("locked", self.script_reload_locked().into()),
        ])))
    }

    pub(super) fn set_script_change_policy_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let Some(policy) = request
            .arguments
            .get("policy")
            .and_then(EditorHostValue::as_str)
            .and_then(parse_script_change_policy)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "SetScriptChangePolicy requires policy: ReloadAndContinue, ReloadAfterPlay, or StopPlayAndReload.",
            );
        };
        self.set_script_change_policy(policy);
        command_response(
            EditorCommandResult::succeeded(
                format!(
                    "Script change policy set to {}.",
                    script_change_policy_label(policy)
                ),
                "scripting",
                vec![crate::session::EditorRefreshHint::Project],
            ),
            Some(object([
                ("policy", script_change_policy_label(policy).into()),
                (
                    "state",
                    script_reload_state_label(self.script_reload_state()).into(),
                ),
            ])),
        )
    }

    pub(super) fn reload_scripts_route(&mut self) -> EditorHostResponse {
        match self.reload_active_play_scripts_with_hooks() {
            Ok(result) => command_response(
                EditorCommandResult::succeeded(
                    result.message.clone(),
                    "scripting",
                    vec![
                        crate::session::EditorRefreshHint::Console,
                        crate::session::EditorRefreshHint::Project,
                        crate::session::EditorRefreshHint::Inspector,
                    ],
                ),
                Some(script_reload_result_value(&result)),
            ),
            Err(message) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Script reload failed: {message}"),
            ),
        }
    }

    pub(super) fn build_scripts_route(&mut self) -> EditorCommandResult {
        if !crate::project::project_builds_scripts(std::path::Path::new(self.project_path()))
            .unwrap_or(true)
        {
            return EditorCommandResult::succeeded(
                crate::project::NO_SCRIPT_BUILD_MESSAGE,
                "scripting",
                Vec::new(),
            );
        }
        self.set_script_reload_state(ScriptReloadState::Building);
        let cancel = crate::project::BuildCancelHandle::new();
        let result = crate::project::prepare_build_scripts_params(self.project_path())
            .and_then(|params| crate::project::run_build_scripts_blocking(&params, &cancel));
        self.apply_script_build_result_with_reload(result)
    }

    pub(super) fn lock_script_reload_route(&mut self) -> EditorHostResponse {
        self.lock_script_reload();
        command_response(
            EditorCommandResult::succeeded(
                "Script reload locked.",
                "scripting",
                vec![crate::session::EditorRefreshHint::Project],
            ),
            Some(object([("locked", true.into())])),
        )
    }

    pub(super) fn unlock_script_reload_route(&mut self) -> EditorHostResponse {
        let unlocked = self.unlock_script_reload();
        command_response(
            EditorCommandResult::succeeded(
                if unlocked {
                    "Script reload unlocked."
                } else {
                    "Script reload was not locked."
                },
                "scripting",
                vec![crate::session::EditorRefreshHint::Project],
            ),
            Some(object([("locked", self.script_reload_locked().into())])),
        )
    }
}
