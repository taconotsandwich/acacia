use crate::host::queries::authoring as authoring_queries;
mod snap_settings;
use crate::host::{command_response, string_arg};
use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::AuthoringRoute};

#[cfg(not(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
)))]
use acacia_editor_protocol::EditorHostErrorKind;

#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
mod navigation;

/// Dispatch the authoring routes that still need the session.
///
/// Probe baking and shader-graph compilation are pure functions of the
/// request, so they are answered by the snapshot query module and this table
/// only forwards to it. A bare session bakes navmeshes against its play backend;
/// a running one bakes them as jobs before the route gets here.
pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: AuthoringRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        AuthoringRoute::Tilemap3DTileDataQuery => authoring_queries::tile_data_query(request),
        AuthoringRoute::Tilemap3DResolveTileDataPath => {
            let stem = match string_arg(request, "stem") {
                Ok(stem) => stem,
                Err(response) => return response,
            };
            match host.resolve_tilemap3d_data_path(&stem) {
                Ok(path) => EditorHostResponse::success(Some(path.into())),
                Err(error) => EditorHostResponse::error(
                    acacia_editor_protocol::EditorHostErrorKind::State,
                    error.to_string(),
                ),
            }
        }
        #[cfg(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        ))]
        AuthoringRoute::AuthoringNavigationBake => host.bake_navmesh_route(request),
        #[cfg(not(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        )))]
        AuthoringRoute::AuthoringNavigationBake => {
            unavailable("a navigation backend (acacia-navigation2d or acacia-navigation3d)")
        }
        AuthoringRoute::AuthoringShaderGraphCompile => {
            authoring_queries::shader_graph_compile(request)
        }
        AuthoringRoute::AuthoringShapeOutlineCompute
        | AuthoringRoute::AuthoringShapeOutlineEvaluate
        | AuthoringRoute::AuthoringShapeOutlineFindNearest
        | AuthoringRoute::AuthoringShapeOutlineSplit
        | AuthoringRoute::AuthoringShapeOutlineIsClockwise => {
            authoring_queries::shape_outline(route, request)
        }
        AuthoringRoute::Terrain2DShapeToolGetState
        | AuthoringRoute::Terrain2DShapeToolSetSelectedPoint
        | AuthoringRoute::Terrain2DShapeToolSelectionChanged => EditorHostResponse::error(
            acacia_editor_protocol::EditorHostErrorKind::State,
            "The Terrain2D shape tool requires a live editor session",
        ),
        AuthoringRoute::Tileset3DFromSelectedModel => EditorHostResponse::error(
            acacia_editor_protocol::EditorHostErrorKind::State,
            "Tileset3D model conversion requires a live editor session",
        ),
        AuthoringRoute::Tilemap3DBrushGetState
        | AuthoringRoute::Tilemap3DBrushSetState
        | AuthoringRoute::Tilemap3DBrushChanged => EditorHostResponse::error(
            acacia_editor_protocol::EditorHostErrorKind::State,
            "The Tilemap3D brush requires a live editor session",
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

#[cfg(not(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
)))]
fn unavailable(requirement: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("This editor build does not include {requirement}."),
    )
}
