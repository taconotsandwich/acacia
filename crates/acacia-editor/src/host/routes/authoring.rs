use crate::host::queries::authoring as authoring_queries;
mod snap_settings;
use crate::host::{command_response, string_arg};
use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::AuthoringRoute};

/// Dispatch the authoring routes that still need the session.
///
/// Probe baking and shader-graph compilation are pure functions of the
/// request, so they are answered by the snapshot query module and this table
/// only forwards to it.
pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: AuthoringRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        AuthoringRoute::AuthoringShaderGraphCompile => {
            authoring_queries::shader_graph_compile(request)
        }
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
