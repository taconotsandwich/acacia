use std::path::PathBuf;

use crate::{
    host::{
        command_response, node_file_to_host_value, object_list_string_field,
        overlay_live_transforms, render_frame_value, request_number, session_value, EditorHost,
        EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
    play::{PlayLog, PlayLogLevel, PlayStepResult},
    service::{EditorCommandResult, EditorRefreshHint},
    state::{ConsoleEntry, ConsoleLevel},
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.EditorApplication.Session" => Some(EditorHostResponse::success(Some(
            session_value(&host.service.snapshot(), &host.play_mode_state),
        ))),
        "Acacia.Editor.EditorApplication.PlayModeState" => Some(EditorHostResponse::success(Some(
            host.play_mode_state.clone().into(),
        ))),
        "Acacia.Editor.EditorApplication.EnterPlayMode" => {
            if host.console_clear_on_play {
                let _ = host.service.clear_console();
            }
            Some(if host.play_backend.is_some() {
                host.enter_play_with_backend()
            } else {
                host.play_mode_state = "Playing".to_string();
                command_response(
                    EditorCommandResult::succeeded(
                        "Entered play mode.",
                        "editor",
                        vec![EditorRefreshHint::Project],
                    ),
                    None,
                )
            })
        }
        "Acacia.Editor.EditorApplication.PausePlayMode" => {
            host.play_mode_state = "Paused".to_string();
            Some(command_response(
                EditorCommandResult::succeeded(
                    "Paused play mode.",
                    "editor",
                    vec![EditorRefreshHint::Project],
                ),
                None,
            ))
        }
        "Acacia.Editor.EditorApplication.StepFrame" => Some(if host.play_backend.is_some() {
            let frames = request
                .arguments
                .get("frames")
                .and_then(EditorHostValue::as_u64)
                .unwrap_or(1)
                .max(1) as u32;
            host.step_play_with_backend(frames)
        } else {
            if host.play_mode_state == "Edit" {
                host.play_mode_state = "Paused".to_string();
            }
            command_response(
                EditorCommandResult::succeeded(
                    "Stepped one editor frame.",
                    "editor",
                    vec![EditorRefreshHint::Project],
                ),
                None,
            )
        }),
        "Acacia.Editor.EditorApplication.ExitPlayMode" => {
            let exit_err = host
                .play_backend
                .as_mut()
                .and_then(|backend| backend.exit().err());
            Some(if let Some(err) = exit_err {
                EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Exit play failed: {err}"),
                )
            } else {
                host.play_mode_state = "Edit".to_string();
                command_response(
                    EditorCommandResult::succeeded(
                        "Exited play mode.",
                        "editor",
                        vec![EditorRefreshHint::Project],
                    ),
                    None,
                )
            })
        }
        "Acacia.Editor.EditorApplication.PlayStateSnapshot" => Some(host.play_state_snapshot()),
        "Acacia.Editor.EditorApplication.SendCommand" => {
            Some(host.send_command_to_backend(request))
        }
        "Acacia.Editor.EditorApplication.SendInput" => Some(host.send_input_to_backend(request)),
        "Acacia.Editor.EditorApplication.SendPointer" => {
            Some(host.send_pointer_to_backend(request))
        }
        "Acacia.Editor.EditorApplication.RenderFrame" => Some(host.render_frame_route(request)),
        "Acacia.Editor.EditorApplication.SaveCurrentWorld"
        | "Acacia.Editor.EditorApplication.SaveAll" => {
            Some(command_response(host.service.save_world(), None))
        }
        "Acacia.Editor.EditorApplication.RepaintAll" => Some(command_response(
            EditorCommandResult::no_op("Repaint requested.", "editor", Vec::new()),
            None,
        )),
        _ => None,
    }
}

impl EditorHost {
    /// Forward play-session logs to the editor console so they appear in
    /// `consoleEntries` snapshots alongside editor messages.
    fn forward_play_logs(&mut self, logs: Vec<PlayLog>) {
        let mut pause_for_error = false;
        for log in logs {
            let level = match log.level {
                PlayLogLevel::Info => ConsoleLevel::Info,
                PlayLogLevel::Warn => ConsoleLevel::Warn,
                PlayLogLevel::Error => ConsoleLevel::Error,
            };
            pause_for_error |= self.console_error_pause_enabled && level == ConsoleLevel::Error;
            self.service.push_console_entry(ConsoleEntry {
                level,
                message: log.message,
                source: log.source,
            });
        }
        if pause_for_error && self.play_mode_state == "Playing" {
            self.play_mode_state = "Paused".to_string();
        }
    }

    fn enter_play_with_backend(&mut self) -> EditorHostResponse {
        if !self.service.has_world() {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No world document is loaded to play.",
            );
        }
        let node_file = match self.service.to_node_file() {
            Ok(node_file) => node_file,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to serialize world document for play: {err}"),
                )
            }
        };
        let project_root = PathBuf::from(self.service.project_path());
        let outcome = {
            let backend = self.play_backend.as_mut().expect("backend present");
            backend.enter(&node_file, &project_root)
        };
        self.finish_play_step(outcome, "Entered play mode.")
    }

    fn step_play_with_backend(&mut self, frames: u32) -> EditorHostResponse {
        let outcome = {
            let backend = self.play_backend.as_mut().expect("backend present");
            backend.step(frames)
        };
        self.finish_play_step(outcome, &format!("Stepped {frames} frame(s)."))
    }

    fn finish_play_step(
        &mut self,
        outcome: Result<PlayStepResult, crate::play::PlayError>,
        message: &str,
    ) -> EditorHostResponse {
        match outcome {
            Ok(result) => {
                self.play_mode_state = "Playing".to_string();
                self.forward_play_logs(result.logs);
                command_response(
                    EditorCommandResult::succeeded(
                        message.to_string(),
                        "editor",
                        vec![
                            crate::service::EditorRefreshHint::Project,
                            crate::service::EditorRefreshHint::Console,
                        ],
                    ),
                    None,
                )
            }
            Err(err) => {
                EditorHostResponse::error(EditorHostErrorKind::State, format!("Play failed: {err}"))
            }
        }
    }

    fn play_state_snapshot(&self) -> EditorHostResponse {
        let Some(backend) = self.play_backend.as_ref() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        if !backend.is_active() {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No active play session.",
            );
        }
        match backend.snapshot() {
            Ok(node_file) => EditorHostResponse::success(Some(node_file_to_host_value(&node_file))),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Play snapshot failed: {err}"),
            ),
        }
    }

    /// Inject a string command into a live play session's script field — the
    /// headless "input" path for command-driven games. Forwards `script`,
    /// `field` (default `"Command"`), and `value` to the runtime backend, which
    /// writes the field so the running script reads it on the next `StepFrame`.
    fn send_command_to_backend(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(backend) = self.play_backend.as_mut() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        let Some(script) = request
            .arguments
            .get("script")
            .and_then(EditorHostValue::as_str)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "SendCommand requires a 'script' string argument (the script class name).",
            );
        };
        let field = request
            .arguments
            .get("field")
            .and_then(EditorHostValue::as_str)
            .unwrap_or("Command");
        let Some(value) = request
            .arguments
            .get("value")
            .and_then(EditorHostValue::as_str)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "SendCommand requires a 'value' string argument.",
            );
        };
        match backend.send_command(script, field, value) {
            Ok(()) => command_response(
                EditorCommandResult::succeeded(
                    format!("Sent command to {script}.{field}."),
                    "editor",
                    vec![crate::service::EditorRefreshHint::Console],
                ),
                None,
            ),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Send command failed: {err}"),
            ),
        }
    }

    /// Drive the live play session's keyboard — the headless "input" path for
    /// real-time games. `keys` is the set of control names held this frame (e.g.
    /// `["ArrowRight", "Space"]`); an absent or empty list releases all keys. The
    /// backend feeds raw device state so a running script reads it through the
    /// normal `Keyboard` API on the next `StepFrame`. The agent is the player.
    fn send_input_to_backend(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(backend) = self.play_backend.as_mut() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        // Accept a list of control names, a single name string, or nothing
        // (release all). Reject any non-string entry rather than silently
        // dropping it, so a malformed request is visible to the agent.
        let keys: Vec<String> = match request.arguments.get("keys") {
            None => Vec::new(),
            Some(EditorHostValue::List(_)) => {
                match object_list_string_field(&request.arguments, "keys") {
                    Some(keys) => keys,
                    None => {
                        return EditorHostResponse::error(
                            EditorHostErrorKind::InvalidArguments,
                            "SendInput 'keys' must be a list of control-name strings (e.g. \"ArrowLeft\").",
                        )
                    }
                }
            }
            Some(value) => match value.as_str() {
                Some(key) if !key.is_empty() => vec![key.to_string()],
                Some(_) => Vec::new(),
                None => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        "SendInput 'keys' must be a string or a list of strings.",
                    )
                }
            },
        };

        match backend.send_input(&keys) {
            Ok(()) => {
                let message = if keys.is_empty() {
                    "Released all keys.".to_string()
                } else {
                    format!("Holding keys: {}.", keys.join(", "))
                };
                command_response(
                    EditorCommandResult::succeeded(message, "editor", Vec::new()),
                    None,
                )
            }
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Send input failed: {err}"),
            ),
        }
    }

    /// Forward a pointer position + held buttons to the running play session
    /// (the pointer counterpart to SendInput). `buttons` accepts a list of names,
    /// a single name, or nothing (release all). Mirrors `send_input_to_backend`.
    fn send_pointer_to_backend(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let (Some(x), Some(y)) = (request_number(request, "x"), request_number(request, "y"))
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "SendPointer requires numeric 'x' and 'y'.",
            );
        };
        let buttons: Vec<String> = match request.arguments.get("buttons") {
            None => Vec::new(),
            Some(EditorHostValue::List(_)) => {
                match object_list_string_field(&request.arguments, "buttons") {
                    Some(buttons) => buttons,
                    None => {
                        return EditorHostResponse::error(
                            EditorHostErrorKind::InvalidArguments,
                            "SendPointer 'buttons' must be a list of button-name strings (e.g. \"LeftButton\").",
                        )
                    }
                }
            }
            Some(value) => match value.as_str() {
                Some(button) if !button.is_empty() => vec![button.to_string()],
                Some(_) => Vec::new(),
                None => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        "SendPointer 'buttons' must be a string or a list of strings.",
                    )
                }
            },
        };
        let Some(backend) = self.play_backend.as_mut() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        match backend.send_pointer(x as f32, y as f32, &buttons) {
            Ok(()) => {
                let message = if buttons.is_empty() {
                    format!("Pointer at ({x:.1}, {y:.1}), no buttons.")
                } else {
                    format!(
                        "Pointer at ({x:.1}, {y:.1}), holding: {}.",
                        buttons.join(", ")
                    )
                };
                command_response(
                    EditorCommandResult::succeeded(message, "editor", Vec::new()),
                    None,
                )
            }
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Send pointer failed: {err}"),
            ),
        }
    }

    /// Render the current world to an image file (a headless "screenshot") so an
    /// agent can see what it is building. Forwards the current world + an output
    /// path and size to the runtime backend, which renders offscreen and writes
    /// the PNG. Returns the path plus a cheap content summary.
    fn render_frame_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if self.play_backend.is_none() {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        }
        let Some(path) = request
            .arguments
            .get("path")
            .or_else(|| request.arguments.get("output"))
            .and_then(EditorHostValue::as_str)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "RenderFrame requires a 'path' string argument (the output image file).",
            );
        };
        let width = request
            .arguments
            .get("width")
            .and_then(EditorHostValue::as_u64)
            .unwrap_or(640)
            .clamp(1, 8192) as u32;
        let height = request
            .arguments
            .get("height")
            .and_then(EditorHostValue::as_u64)
            .unwrap_or(360)
            .clamp(1, 8192) as u32;

        let mut node_file = match self.service.to_node_file() {
            Ok(node_file) => node_file,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to serialize world document for render: {err}"),
                )
            }
        };
        // If a play session is live, overlay its current transforms onto the
        // authored world so the screenshot shows the *running* game (e.g. a
        // moving player) rather than the static start pose. The authored world
        // supplies the render components (camera, meshes) the play tier may not
        // carry; the live world supplies updated positions, matched by node id.
        if let Some(backend) = self.play_backend.as_ref() {
            if backend.is_active() {
                if let Ok(live) = backend.snapshot() {
                    overlay_live_transforms(&mut node_file, &live);
                }
            }
        }
        let project_root = PathBuf::from(self.service.project_path());
        let output = PathBuf::from(path);
        let backend = self.play_backend.as_mut().expect("backend present");
        match backend.render_frame(&node_file, &project_root, width, height, &output) {
            Ok(frame) => EditorHostResponse::success(Some(render_frame_value(&frame))),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Render failed: {err}"),
            ),
        }
    }
}
