use crate::session::EditorSession;
use acacia_editor_protocol::{routes::AuthoringRoute, EditorHostRequest, EditorHostResponse};

#[cfg(any(
    not(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    )),
    not(feature = "editor-package-acacia-render3d"),
    not(feature = "editor-package-acacia-render")
))]
use acacia_editor_protocol::EditorHostErrorKind;

#[cfg(feature = "editor-package-acacia-render3d")]
mod lighting;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
mod navigation;
#[cfg(feature = "editor-package-acacia-render")]
mod shader_graph;

pub(in crate::host) fn dispatch(
    _host: &mut EditorSession,
    route: AuthoringRoute,
    _request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        #[cfg(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        ))]
        AuthoringRoute::AuthoringNavigationBake => _host.bake_navmesh_route(_request),
        #[cfg(not(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        )))]
        AuthoringRoute::AuthoringNavigationBake => {
            unavailable("a navigation backend (acacia-navigation2d or acacia-navigation3d)")
        }
        #[cfg(feature = "editor-package-acacia-render3d")]
        AuthoringRoute::AuthoringLightingBakeProbes => _host.lighting_bake_route(_request),
        #[cfg(not(feature = "editor-package-acacia-render3d"))]
        AuthoringRoute::AuthoringLightingBakeProbes => {
            unavailable("engine package 'acacia-render3d'")
        }
        #[cfg(feature = "editor-package-acacia-render")]
        AuthoringRoute::AuthoringShaderGraphCompile => _host.shader_graph_compile_route(_request),
        #[cfg(not(feature = "editor-package-acacia-render"))]
        AuthoringRoute::AuthoringShaderGraphCompile => {
            unavailable("engine package 'acacia-render'")
        }
    }
}

#[cfg(any(
    not(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    )),
    not(feature = "editor-package-acacia-render3d"),
    not(feature = "editor-package-acacia-render")
))]
fn unavailable(requirement: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("This editor build does not include {requirement}."),
    )
}
