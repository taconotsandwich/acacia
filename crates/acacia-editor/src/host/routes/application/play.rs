use std::path::PathBuf;

use crate::{
    host::{
        route_args::{host_integer, object_list_string_field, optional_integer_arg_in, request_number},
        values::{command_response, node_file_to_host_value, object, render_frame_value},
    },
    package::PresetCounts,
    session::{EditorCommandResult, EditorSession, PlayPlanCount, PlayPlanOption, PlayPlanSource},
};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};

/// The width and height, in pixels, a rendered frame may have.
const FRAME_PIXELS: std::ops::RangeInclusive<u32> = 1..=8192;

pub(super) fn enter(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let plan = request.arguments.get("plan").and_then(EditorHostValue::as_str);
    command_result(session.enter_play_plan(plan))
}

pub(super) fn plans(session: &EditorSession) -> EditorHostResponse {
    match session.play_plans() {
        Ok(plans) => {
            EditorHostResponse::success(Some(EditorHostValue::List(plans.into_iter().map(plan_value).collect())))
        }
        Err(error) => state_error(error),
    }
}

pub(super) fn choose_plan(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(plan) = request.arguments.get("plan").and_then(EditorHostValue::as_str) else {
        return invalid("ChoosePlan requires a 'plan' string argument (the name of a plan).");
    };
    let counts = || {
        Ok(PresetCounts {
            servers: count(request, "servers")?,
            clients: count(request, "clients")?,
            bots: count(request, "bots")?,
        })
    };
    match counts() {
        Ok(counts) => command_result(session.choose_play_plan(plan, counts)),
        Err(response) => response,
    }
}

pub(super) fn focus(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(name) = request.arguments.get("name").and_then(EditorHostValue::as_str) else {
        return invalid("Focus requires a 'name' string argument (the name of a running game).");
    };
    command_result(session.focus_play_game(name))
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

pub(super) fn send_command(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(script) = request.arguments.get("script").and_then(EditorHostValue::as_str) else {
        return invalid("SendCommand requires a 'script' string argument (the script class name).");
    };
    let field = request
        .arguments
        .get("field")
        .and_then(EditorHostValue::as_str)
        .unwrap_or("Command");
    let Some(value) = request.arguments.get("value").and_then(EditorHostValue::as_str) else {
        return invalid("SendCommand requires a 'value' string argument.");
    };
    command_result(session.send_play_command(script, field, value))
}

pub(super) fn send_input(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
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

pub(super) fn send_pointer(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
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

pub(super) fn render_frame(session: &mut EditorSession, request: &EditorHostRequest) -> EditorHostResponse {
    let Some(path) = request.arguments.get("path").and_then(EditorHostValue::as_str) else {
        return invalid("RenderFrame requires a 'path' string argument (the output image file).");
    };
    // In Play, a session that draws its own frames answers with the frame
    // the Game View shows, at the Game View's size. A size the request asks
    // for outside the image range is refused; the Game View's own size is
    // brought into it.
    let (default_width, default_height) = session.play_frame_size().unwrap_or((640, 360));
    let width = match optional_integer_arg_in(request, "width", FRAME_PIXELS) {
        Ok(width) => width.unwrap_or(default_width.clamp(*FRAME_PIXELS.start(), *FRAME_PIXELS.end())),
        Err(response) => return response,
    };
    let height = match optional_integer_arg_in(request, "height", FRAME_PIXELS) {
        Ok(height) => height.unwrap_or(default_height.clamp(*FRAME_PIXELS.start(), *FRAME_PIXELS.end())),
        Err(response) => return response,
    };
    match session.render_play_frame(&PathBuf::from(path), width, height) {
        Ok(frame) => EditorHostResponse::success(Some(render_frame_value(&frame))),
        Err(message) => state_error(message),
    }
}

fn plan_value(plan: PlayPlanOption) -> EditorHostValue {
    let (source, package) = match plan.source {
        PlayPlanSource::Editor => ("editor", EditorHostValue::Null),
        PlayPlanSource::Project => ("project", EditorHostValue::Null),
        PlayPlanSource::Package(package) => ("package", package.to_owned().into()),
    };
    object([
        ("name", plan.name.into()),
        ("source", source.to_owned().into()),
        ("package", package),
        ("chosen", plan.chosen.into()),
        ("counts", plan.counts.map_or(EditorHostValue::Null, counts_value)),
    ])
}

fn counts_value(counts: PresetCounts<PlayPlanCount>) -> EditorHostValue {
    object([
        ("servers", count_value(counts.servers)),
        ("clients", count_value(counts.clients)),
        ("bots", count_value(counts.bots)),
    ])
}

fn count_value(count: PlayPlanCount) -> EditorHostValue {
    object([
        ("value", u64::from(count.value).into()),
        ("default", u64::from(count.default).into()),
        ("limit", u64::from(count.limit).into()),
    ])
}

/// The number `key` of a preset, when the request sets it.
fn count(request: &EditorHostRequest, key: &str) -> Result<Option<u16>, EditorHostResponse> {
    let Some(value) = request.arguments.get(key) else {
        return Ok(None);
    };
    match host_integer::<u16>(value) {
        Some(count) => Ok(Some(count)),
        None => Err(invalid(format!(
            "ChoosePlan '{key}' must be a whole number from 0 to {}.",
            u16::MAX
        ))),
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

fn command_result<E: std::fmt::Display>(result: Result<EditorCommandResult, E>) -> EditorHostResponse {
    match result {
        Ok(result) => command_response(result, None),
        Err(message) => state_error(message.to_string()),
    }
}

fn invalid(message: impl Into<String>) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message)
}

fn state_error(message: impl std::fmt::Display) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::State, message.to_string())
}
