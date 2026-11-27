mod snap_settings;
use crate::host::{command_response, string_arg};
use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::AuthoringRoute};

/// Dispatch the authoring routes that need the session.
pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: AuthoringRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        AuthoringRoute::Tileset3DFromSelectedModel => EditorHostResponse::error(
            acacia_editor_protocol::EditorHostErrorKind::State,
            "Tileset3D model conversion requires a live editor session",
        ),
        AuthoringRoute::AuthoringEditorToolsSetActive => match string_arg(request, "tool") {
            Ok(tool) => command_response(host.activate_tool(&tool), None),
            Err(response) => response,
        },
        AuthoringRoute::ViewportsViewportSnapSettings => snap_settings::dispatch(host, request),
        AuthoringRoute::ViewportsViewportActiveTool => {
            match acacia_editor_protocol::routes::viewport_active_tool_value(&request.arguments) {
                Ok(None) => EditorHostResponse::success(Some(host.active_tool().as_str().into())),
                Ok(Some(tool)) => command_response(host.activate_tool(tool), None),
                Err(message) => EditorHostResponse::error(
                    acacia_editor_protocol::EditorHostErrorKind::InvalidArguments,
                    message,
                ),
            }
        }
    }
}
