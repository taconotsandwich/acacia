//! Authoring queries that are pure functions of their request arguments.
//!
//! Probe baking and shader-graph compilation read nothing from the editor at
//! all: every input arrives in the request and the answer is computed by the
//! engine packages. They therefore live here rather than on the session, and
//! the snapshot path and the session path call the same functions.

use acacia_editor_protocol::routes::AuthoringRoute;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

pub(in crate::host) fn answer(
    route: AuthoringRoute,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match route {
        // Navmesh baking needs the live play backend, so it is a
        // `RouteKind::CommandValue` route, and activating a tool is a command:
        // neither arrives here.
        AuthoringRoute::AuthoringNavigationBake
        | AuthoringRoute::AuthoringEditorToolsSetActive
        | AuthoringRoute::ViewportsViewportActiveTool => None,
        AuthoringRoute::AuthoringLightingBakeProbes => Some(lighting_bake(request)),
        AuthoringRoute::AuthoringShaderGraphCompile => Some(shader_graph_compile(request)),
    }
}

/// Bake irradiance samples for the requested probe positions.
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(in crate::host) fn lighting_bake(request: &EditorHostRequest) -> EditorHostResponse {
    use crate::host::{
        host_vec3, object, parse_bake_directional_lights, parse_bake_point_lights, vec3_value,
    };
    use acacia_editor_protocol::EditorHostValue;

    let probes = match request.arguments.get("probes") {
        Some(EditorHostValue::List(items)) => {
            let mut probes = Vec::with_capacity(items.len());
            for item in items {
                match host_vec3(item) {
                    Some(probe) => probes.push(probe),
                    None => {
                        return EditorHostResponse::error(
                            EditorHostErrorKind::InvalidArguments,
                            "each 'probes' entry must be a [x, y, z] position.",
                        )
                    }
                }
            }
            probes
        }
        _ => {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Lighting.BakeProbes requires a 'probes' list of [x, y, z] positions.",
            )
        }
    };
    let ambient = request
        .arguments
        .get("ambient")
        .and_then(host_vec3)
        .unwrap_or([0.0; 3]);
    let directionals = match parse_bake_directional_lights(request) {
        Ok(lights) => lights,
        Err(response) => return response,
    };
    let points = match parse_bake_point_lights(request) {
        Ok(lights) => lights,
        Err(response) => return response,
    };
    let samples = acacia_light3d::bake_light_probes(ambient, &directionals, &points, &probes);
    let list = samples
        .into_iter()
        .map(|sample| {
            object([
                ("position", vec3_value(sample.position)),
                ("irradiance", vec3_value(sample.irradiance)),
            ])
        })
        .collect::<Vec<_>>();
    EditorHostResponse::success(Some(EditorHostValue::List(list)))
}

#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
pub(in crate::host) fn lighting_bake(_request: &EditorHostRequest) -> EditorHostResponse {
    unavailable("engine package 'acacia-rendering3d'")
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

#[cfg(any(
    not(feature = "editor-package-acacia-rendering3d"),
    not(feature = "editor-package-acacia-graph")
))]
fn unavailable(requirement: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("This editor build does not include {requirement}."),
    )
}
