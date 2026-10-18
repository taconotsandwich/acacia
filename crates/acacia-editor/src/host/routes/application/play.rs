use std::path::PathBuf;

use crate::{
    host::{
        command_response, node_file_to_host_value, object_list_string_field, render_frame_value,
        request_number,
    },
    session::{EditorCommandResult, EditorSession},
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

pub(super) fn enter(session: &mut EditorSession) -> EditorHostResponse {
    command_result(session.enter_play_mode().map_err(|error| error.to_string()))
}

pub(super) fn pause(session: &mut EditorSession) -> EditorHostResponse {
    command_result(session.pause_play_mode())
}

pub(super) fn step(session: &mut EditorSession, frames: u32) -> EditorHostResponse {
    command_result(session.step_play_mode(frames))
}

pub(super) fn exit(session: &mut EditorSession) -> EditorHostResponse {
    command_result(session.exit_play_mode())
}

pub(super) fn snapshot(session: &EditorSession) -> EditorHostResponse {
    match session.play_snapshot() {
        Ok(world) => EditorHostResponse::success(Some(node_file_to_host_value(&world))),
        Err(message) => state_error(message),
    }
}

pub(super) fn send_command(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let Some(script) = request
        .arguments
        .get("script")
        .and_then(EditorHostValue::as_str)
    else {
        return invalid("SendCommand requires a 'script' string argument (the script class name).");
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
        return invalid("SendCommand requires a 'value' string argument.");
    };
    command_result(session.send_play_command(script, field, value))
}

pub(super) fn send_input(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let keys = match string_list_or_one(
        request,
        "keys",
        "SendInput 'keys' must be a list of control-name strings (e.g. \"ArrowLeft\").",
        "SendInput 'keys' must be a string or a list of strings.",
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    command_result(session.send_play_input(&keys))
}

pub(super) fn send_pointer(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let (Some(x), Some(y)) = (request_number(request, "x"), request_number(request, "y")) else {
        return invalid("SendPointer requires numeric 'x' and 'y'.");
    };
    let buttons = match string_list_or_one(
        request,
        "buttons",
        "SendPointer 'buttons' must be a list of button-name strings (e.g. \"LeftButton\").",
        "SendPointer 'buttons' must be a string or a list of strings.",
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    command_result(session.send_play_pointer(x as f32, y as f32, &buttons))
}

pub(super) fn render_frame(
    session: &mut EditorSession,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    let Some(path) = request
        .arguments
        .get("path")
        .and_then(EditorHostValue::as_str)
    else {
        return invalid("RenderFrame requires a 'path' string argument (the output image file).");
    };
    // In Play, a session that draws its own frames answers with the frame
    // the Game View shows, at the Game View's size.
    let (default_width, default_height) = session.play_frame_size().unwrap_or((640, 360));
    let width = request
        .arguments
        .get("width")
        .and_then(EditorHostValue::as_u64)
        .unwrap_or(default_width.into())
        .clamp(1, 8192) as u32;
    let height = request
        .arguments
        .get("height")
        .and_then(EditorHostValue::as_u64)
        .unwrap_or(default_height.into())
        .clamp(1, 8192) as u32;
    match session.render_play_frame(&PathBuf::from(path), width, height) {
        Ok(frame) => EditorHostResponse::success(Some(render_frame_value(&frame))),
        Err(message) => state_error(message),
    }
}

fn string_list_or_one(
    request: &EditorHostRequest,
    key: &str,
    list_error: &'static str,
    scalar_error: &'static str,
) -> Result<Vec<String>, EditorHostResponse> {
    match request.arguments.get(key) {
        None => Ok(Vec::new()),
        Some(EditorHostValue::List(_)) => {
            object_list_string_field(&request.arguments, key).ok_or_else(|| invalid(list_error))
        }
        Some(value) => match value.as_str() {
            Some(value) if !value.is_empty() => Ok(vec![value.to_string()]),
            Some(_) => Ok(Vec::new()),
            None => Err(invalid(scalar_error)),
        },
    }
}

fn command_result(result: Result<EditorCommandResult, String>) -> EditorHostResponse {
    match result {
        Ok(result) => command_response(result, None),
        Err(message) => state_error(message),
    }
}

fn invalid(message: impl Into<String>) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
}

fn state_error(message: impl Into<String>) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::State, message)
}
