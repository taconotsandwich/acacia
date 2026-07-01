#[path = "application/play.rs"]
mod play_routes;

use crate::{
    host::{
        command_response, session_value, EditorHost, EditorHostErrorKind, EditorHostRequest,
        EditorHostResponse, EditorHostValue,
    },
    service::{EditorCommandResult, EditorRefreshHint},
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
