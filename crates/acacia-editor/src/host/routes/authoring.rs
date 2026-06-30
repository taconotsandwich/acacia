#[cfg(feature = "editor-package-acacia-render3d")]
mod lighting;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
mod navigation;
#[cfg(feature = "editor-package-acacia-render")]
mod shader_graph;

use crate::host::{EditorHost, EditorHostRequest, EditorHostResponse};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    #[cfg(not(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d",
        feature = "editor-package-acacia-render3d",
        feature = "editor-package-acacia-render"
    )))]
    let _ = host;

    match request.api.as_str() {
        #[cfg(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        ))]
        "Acacia.Editor.Authoring.Navigation.Bake" => Some(host.bake_navmesh_route(request)),
        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Authoring.Lighting.BakeProbes" => Some(host.lighting_bake_route(request)),
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Authoring.ShaderGraph.Compile" => {
            Some(host.shader_graph_compile_route(request))
        }
        _ => None,
    }
}
