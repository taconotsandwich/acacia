use std::path::PathBuf;

use crate::{
    host::{
        command_response, object, optional_string_arg, parse_script_change_policy,
        script_change_policy_label, script_reload_result_value, script_reload_state_label,
        string_arg, EditorHost, EditorHostErrorKind, EditorHostRequest, EditorHostResponse,
        EditorHostValue,
    },
    play::ScriptReloadResult,
    service::{
        EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, ScriptChangePolicy,
        ScriptReloadState,
    },
    state::{ConsoleEntry, ConsoleLevel},
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Build.BuildScripts" => {
            Some(command_response(host.build_scripts_route(), None))
        }
        "Acacia.Editor.Scripting.ScriptReloadState" => Some(host.scripting_reload_state_route()),
        "Acacia.Editor.Scripting.SetScriptChangePolicy" => {
            Some(host.set_script_change_policy_route(request))
        }
        "Acacia.Editor.Scripting.ReloadScripts" => Some(host.reload_scripts_route()),
        "Acacia.Editor.Scripting.LockScriptReload" => Some(host.lock_script_reload_route()),
        "Acacia.Editor.Scripting.UnlockScriptReload" => Some(host.unlock_script_reload_route()),
        "Acacia.Editor.Build.BuildPlayer" => Some(host.build_player_route(request)),
        "Acacia.Editor.Build.CreateScript" => Some(host.build_create_script_route(request)),
        _ => None,
    }
}

impl EditorHost {
    pub fn apply_script_build_result_with_reload(
        &mut self,
        result: Result<crate::project::BuildOutcome, crate::project::EditorProjectError>,
    ) -> EditorCommandResult {
        let build_result = self.service.apply_script_build_result(result);
        if build_result.status == EditorCommandStatus::Failed {
            return build_result;
        }

        let Some(backend) = self.play_backend.as_ref() else {
            self.service
                .set_script_reload_state(ScriptReloadState::Idle);
            return build_result;
        };
        if !backend.is_active() || !backend.scripts_loaded() {
            self.service
                .set_script_reload_state(ScriptReloadState::Idle);
            return build_result;
        }

        if self.service.script_reload_locked() {
            self.service
                .set_script_reload_state(ScriptReloadState::ReloadPending);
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

        match self.service.script_change_policy() {
            ScriptChangePolicy::ReloadAndContinue => match self.reload_active_play_scripts() {
                Ok(reload) => self.merge_script_reload_message(build_result, &reload.message),
                Err(message) => EditorCommandResult::failed(
                    format!("C# scripts built, but script reload failed: {message}"),
                    "scripting",
                    EditorCommandErrorKind::State,
                    vec![
                        crate::service::EditorRefreshHint::Console,
                        crate::service::EditorRefreshHint::Project,
                        crate::service::EditorRefreshHint::Jobs,
                    ],
                ),
            },
            ScriptChangePolicy::ReloadAfterPlay => {
                self.service
                    .set_script_reload_state(ScriptReloadState::ReloadPending);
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
                let exit_result = self
                    .play_backend
                    .as_mut()
                    .expect("backend checked above")
                    .exit();
                match exit_result {
                    Ok(()) => {
                        self.play_mode_state = "Edit".to_string();
                        self.service
                            .set_script_reload_state(ScriptReloadState::Idle);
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
                        self.service
                            .set_script_reload_state(ScriptReloadState::ReloadFailed);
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
                                crate::service::EditorRefreshHint::Console,
                                crate::service::EditorRefreshHint::Project,
                                crate::service::EditorRefreshHint::Jobs,
                            ],
                        )
                    }
                }
            }
        }
    }

    fn reload_active_play_scripts(&mut self) -> Result<ScriptReloadResult, String> {
        if self.service.script_reload_locked() {
            self.service
                .set_script_reload_state(ScriptReloadState::ReloadPending);
            return Err("script reload is locked".to_string());
        }
        let Some(backend) = self.play_backend.as_ref() else {
            return Err("no play backend is installed".to_string());
        };
        if !backend.is_active() {
            self.service
                .set_script_reload_state(ScriptReloadState::Idle);
            return Err("no play session is active".to_string());
        }
        if !backend.scripts_loaded() {
            self.service
                .set_script_reload_state(ScriptReloadState::Idle);
            return Err("the active play session has no loaded managed scripts".to_string());
        }

        self.service
            .set_script_reload_state(ScriptReloadState::Reloading);
        self.emit_script_reload_hook(
            "before script reload",
            "Before script reload.",
            ConsoleLevel::Info,
        );
        let project_root = PathBuf::from(self.service.project_path());
        let outcome = self
            .play_backend
            .as_mut()
            .expect("backend checked above")
            .reload_scripts(&project_root);
        match outcome {
            Ok(result) => {
                self.service
                    .set_script_reload_state(ScriptReloadState::Idle);
                self.emit_script_reload_hook(
                    "after script reload",
                    result.message.clone(),
                    ConsoleLevel::Info,
                );
                Ok(result)
            }
            Err(err) => {
                let message = err.to_string();
                self.service
                    .set_script_reload_state(ScriptReloadState::ReloadFailed);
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
            crate::service::EditorRefreshHint::Console,
            crate::service::EditorRefreshHint::Project,
            crate::service::EditorRefreshHint::Inspector,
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
        self.service.push_console_entry(ConsoleEntry {
            level,
            message: message.into(),
            source: hook.into(),
        });
    }

    fn scripting_reload_state_route(&self) -> EditorHostResponse {
        EditorHostResponse::success(Some(object([
            (
                "state",
                script_reload_state_label(self.service.script_reload_state()).into(),
            ),
            (
                "policy",
                script_change_policy_label(self.service.script_change_policy()).into(),
            ),
            ("locked", self.service.script_reload_locked().into()),
        ])))
    }

    fn set_script_change_policy_route(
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
        self.service.set_script_change_policy(policy);
        command_response(
            EditorCommandResult::succeeded(
                format!(
                    "Script change policy set to {}.",
                    script_change_policy_label(policy)
                ),
                "scripting",
                vec![crate::service::EditorRefreshHint::Project],
            ),
            Some(object([
                ("policy", script_change_policy_label(policy).into()),
                (
                    "state",
                    script_reload_state_label(self.service.script_reload_state()).into(),
                ),
            ])),
        )
    }

    fn reload_scripts_route(&mut self) -> EditorHostResponse {
        match self.reload_active_play_scripts() {
            Ok(result) => command_response(
                EditorCommandResult::succeeded(
                    result.message.clone(),
                    "scripting",
                    vec![
                        crate::service::EditorRefreshHint::Console,
                        crate::service::EditorRefreshHint::Project,
                        crate::service::EditorRefreshHint::Inspector,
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

    fn build_scripts_route(&mut self) -> EditorCommandResult {
        self.service
            .set_script_reload_state(ScriptReloadState::Building);
        let cancel = crate::project::BuildCancelHandle::new();
        let result = crate::project::prepare_build_scripts_params(self.service.project_path())
            .and_then(|params| crate::project::run_build_scripts_blocking(&params, &cancel));
        self.apply_script_build_result_with_reload(result)
    }

    fn lock_script_reload_route(&mut self) -> EditorHostResponse {
        self.service.lock_script_reload();
        command_response(
            EditorCommandResult::succeeded(
                "Script reload locked.",
                "scripting",
                vec![crate::service::EditorRefreshHint::Project],
            ),
            Some(object([("locked", true.into())])),
        )
    }

    fn unlock_script_reload_route(&mut self) -> EditorHostResponse {
        let unlocked = self.service.unlock_script_reload();
        command_response(
            EditorCommandResult::succeeded(
                if unlocked {
                    "Script reload unlocked."
                } else {
                    "Script reload was not locked."
                },
                "scripting",
                vec![crate::service::EditorRefreshHint::Project],
            ),
            Some(object([(
                "locked",
                self.service.script_reload_locked().into(),
            )])),
        )
    }

    fn build_player_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let headless = matches!(
            request.arguments.get("headless"),
            Some(EditorHostValue::Bool(true))
        );
        let options = crate::project::PlayerBuildOptions {
            profile: optional_string_arg(request, "profile").unwrap_or_else(|| "dev".to_string()),
            target: optional_string_arg(request, "target"),
            headless,
        };
        let (result, output) = self.service.build_player(options);
        command_response(result, output.map(EditorHostValue::String))
    }

    fn build_create_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        command_response(self.service.create_script_asset(&name), None)
    }
}
