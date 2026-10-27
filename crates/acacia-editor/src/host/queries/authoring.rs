//! Authoring queries that are pure functions of their request arguments.
//!
//! Shader-graph compilation reads nothing from the editor at all: every input
//! arrives in the request and the answer is computed by the engine packages.
//! It therefore lives here rather than on the session, and the snapshot path
//! and the session path call the same function.

use acacia_editor_protocol::routes::AuthoringRoute;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

pub(in crate::host) fn answer(
    route: AuthoringRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match route {
        AuthoringRoute::Tilemap3DTileDataQuery => Some(tile_data_query(request)),
        // Navmesh baking needs the live play backend, so it is a
        // `RouteKind::CommandValue` route, and activating a tool is a command:
        // neither arrives here.
        AuthoringRoute::AuthoringNavigationBake
        | AuthoringRoute::AuthoringEditorToolsSetActive
        | AuthoringRoute::ViewportsViewportActiveTool
        | AuthoringRoute::ViewportsViewportSnapSettings
        | AuthoringRoute::Terrain2DShapeToolGetState
        | AuthoringRoute::Terrain2DShapeToolSetSelectedPoint
        | AuthoringRoute::Terrain2DShapeToolSelectionChanged
        | AuthoringRoute::Tileset3DFromSelectedModel
        | AuthoringRoute::Tilemap3DResolveTileDataPath
        | AuthoringRoute::Tilemap3DBrushGetState
        | AuthoringRoute::Tilemap3DBrushSetState
        | AuthoringRoute::Tilemap3DBrushChanged => None,
        AuthoringRoute::AuthoringShaderGraphCompile => Some(shader_graph_compile(request)),
        AuthoringRoute::AuthoringShapeOutlineCompute
        | AuthoringRoute::AuthoringShapeOutlineEvaluate
        | AuthoringRoute::AuthoringShapeOutlineFindNearest
        | AuthoringRoute::AuthoringShapeOutlineSplit
        | AuthoringRoute::AuthoringShapeOutlineIsClockwise => Some(shape_outline(route, request)),
    }
}

/// Compile a shader graph from the headless authoring API into WGSL.
#[cfg(feature = "editor-package-acacia-graph")]
pub(in crate::host) fn shader_graph_compile(request: &EditorHostRequest) -> EditorHostResponse {
    use crate::host::{host_number, host_vec4};
    use acacia_editor_protocol::EditorHostValue;
    use acacia_shader::{ShaderGraph, ShaderNode};

    let Some(EditorHostValue::List(node_values)) = request.arguments.get("nodes") else {
        return EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "ShaderGraph.Compile requires a 'nodes' list.",
        );
    };
    let node_ref = |fields: &std::collections::BTreeMap<String, EditorHostValue>, key: &str| {
        fields.get(key).and_then(host_number).map(|n| n as u32)
    };
    let mut graph = ShaderGraph::new();
    for value in node_values {
        let EditorHostValue::Object(fields) = value else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "each shader-graph node must be an object.",
            );
        };
        let (Some(id), Some(kind)) = (
            node_ref(fields, "id"),
            fields.get("kind").and_then(EditorHostValue::as_str),
        ) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "each shader-graph node needs a numeric 'id' and a 'kind'.",
            );
        };
        let invalid = |message: &str| {
            EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message.to_string())
        };
        let node = match kind {
            "color" => ShaderNode::Color(match fields.get("value").and_then(host_vec4) {
                Some(color) => color,
                None => return invalid("a 'color' node needs a 'value' [r, g, b, a]."),
            }),
            "scalar" => {
                ShaderNode::Scalar(fields.get("value").and_then(host_number).unwrap_or(0.0) as f32)
            }
            "uv" => ShaderNode::Uv,
            "add" | "multiply" => {
                let (Some(a), Some(b)) = (node_ref(fields, "a"), node_ref(fields, "b")) else {
                    return invalid("an 'add'/'multiply' node needs node ids 'a' and 'b'.");
                };
                if kind == "add" {
                    ShaderNode::Add(a, b)
                } else {
                    ShaderNode::Multiply(a, b)
                }
            }
            "mix" => {
                let (Some(a), Some(b), Some(t)) = (
                    node_ref(fields, "a"),
                    node_ref(fields, "b"),
                    node_ref(fields, "t"),
                ) else {
                    return invalid("a 'mix' node needs node ids 'a', 'b' and 't'.");
                };
                ShaderNode::Mix { a, b, t }
            }
            other => return invalid(&format!("unknown shader-graph node kind '{other}'.")),
        };
        graph.insert(id, node);
    }
    let Some(output) = request
        .arguments
        .get("output")
        .and_then(host_number)
        .map(|n| n as u32)
    else {
        return EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "ShaderGraph.Compile requires a numeric 'output' node id.",
        );
    };
    graph.set_output(output);
    match graph.compile_wgsl() {
        Ok(wgsl) => EditorHostResponse::success(Some(EditorHostValue::String(wgsl))),
        Err(err) => EditorHostResponse::error(
            EditorHostErrorKind::State,
            format!("shader graph compile failed: {err}"),
        ),
    }
}

#[cfg(not(feature = "editor-package-acacia-graph"))]
pub(in crate::host) fn shader_graph_compile(_request: &EditorHostRequest) -> EditorHostResponse {
    unavailable("engine package 'acacia-graph'")
}

#[cfg(not(feature = "editor-package-acacia-graph"))]
fn unavailable(requirement: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("This editor build does not include {requirement}."),
    )
}

#[cfg(feature = "editor-package-acacia-terrain2d")]
#[path = "shape_outline.rs"]
mod shape_outline;

pub(in crate::host) fn shape_outline(
    route: AuthoringRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    #[cfg(feature = "editor-package-acacia-terrain2d")]
    {
        shape_outline::answer(route, request)
    }
    #[cfg(not(feature = "editor-package-acacia-terrain2d"))]
    {
        let _ = (route, request);
        EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            "This editor build does not include engine package 'acacia-terrain2d'.",
        )
    }
}

#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[path = "tile_data.rs"]
mod tile_data;

pub(in crate::host) fn tile_data_query(request: &EditorHostRequest) -> EditorHostResponse {
    #[cfg(feature = "editor-package-acacia-tilemap3d")]
    {
        tile_data::answer(request)
    }
    #[cfg(not(feature = "editor-package-acacia-tilemap3d"))]
    {
        let _ = request;
        EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            "This editor build does not include engine package 'acacia-tilemap3d'.",
        )
    }
}
