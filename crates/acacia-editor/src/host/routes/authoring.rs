mod snap_settings;
use crate::host::{route_args::string_arg, values::command_response};
use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::AuthoringRoute};

/// Dispatch the authoring routes that need the session.
pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: AuthoringRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        AuthoringRoute::AuthoringEditorToolsSetActive => match string_arg(request, "tool") {
            Ok(tool) => command_response(host.activate_tool(&tool), None),
            Err(response) => response,
        },
        AuthoringRoute::ViewportsViewportSnapSettings => snap_settings::dispatch(host, request),
        AuthoringRoute::ViewportsViewportActiveTool => {
            match acacia_editor_protocol::routes::viewport_active_tool_value(&request.arguments) {
                Ok(None) => EditorHostResponse::success(Some(host.active_tool().as_str().into())),
                Ok(Some(tool)) => command_response(host.activate_tool(tool), None),
                Err(error) => EditorHostResponse::error(
                    acacia_editor_protocol::EditorHostErrorKind::InvalidArguments,
                    error.to_string(),
                ),
            }
        }
    }
}
