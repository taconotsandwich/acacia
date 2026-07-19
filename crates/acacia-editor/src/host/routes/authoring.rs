#[cfg(feature = "editor-package-acacia-graph")]
mod graph;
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
    #[cfg(feature = "editor-package-acacia-graph")]
    if let Some(response) = graph::dispatch(host, request) {
        return Some(response);
    }

    #[cfg(not(any(
        feature = "editor-package-acacia-graph",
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

#[cfg(all(test, not(feature = "editor-package-acacia-graph")))]
mod graph_feature_off_tests {
    use crate::host::{
        routes::descriptors::SUPPORTED_ROUTES, EditorHost, EditorHostErrorKind, EditorHostRequest,
    };

    #[test]
    fn graph_routes_are_omitted_when_graph_package_is_disabled() {
        assert!(SUPPORTED_ROUTES
            .iter()
            .all(|route| !route.starts_with("Acacia.Editor.Authoring.Graph.")));

        let mut host = EditorHost::new();
        let response = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Authoring.Graph.Snapshot",
        ));
        assert_eq!(
            response.error.expect("Graph route must be absent").kind,
            EditorHostErrorKind::MissingRoute
        );
    }
}
