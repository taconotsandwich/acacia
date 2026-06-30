#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
use crate::host::{f32_list_arg, nav_bake_report_value, optional_f32_arg, u32_list_arg};
#[cfg(feature = "editor-package-acacia-render")]
use crate::host::{host_number, host_vec4};
#[cfg(feature = "editor-package-acacia-render3d")]
use crate::host::{
    host_vec3, object, parse_bake_directional_lights, parse_bake_point_lights, vec3_value,
};
use crate::host::{EditorHost, EditorHostRequest, EditorHostResponse};
#[cfg(any(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-render3d",
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
use crate::host::{EditorHostErrorKind, EditorHostValue};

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

impl EditorHost {
    /// Compile a shader graph from the headless authoring API into WGSL.
    #[cfg(feature = "editor-package-acacia-render")]
    fn shader_graph_compile_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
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
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    message.to_string(),
                )
            };
            let node = match kind {
                "color" => ShaderNode::Color(match fields.get("value").and_then(host_vec4) {
                    Some(color) => color,
                    None => return invalid("a 'color' node needs a 'value' [r, g, b, a]."),
                }),
                "scalar" => ShaderNode::Scalar(
                    fields.get("value").and_then(host_number).unwrap_or(0.0) as f32,
                ),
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

    #[cfg(feature = "editor-package-acacia-render3d")]
    fn lighting_bake_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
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
        let samples = acacia_light::bake_light_probes(ambient, &directionals, &points, &probes);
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

    /// Bake a navmesh from triangle geometry supplied by the agent. Requires a
    /// runtime backend with navigation support, but no active play session.
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    fn bake_navmesh_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(vertices) = f32_list_arg(request, "vertices") else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Bake requires a 'vertices' list of numbers (flat x, y, z triples).",
            );
        };
        let Some(indices) = u32_list_arg(request, "indices") else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Bake requires an 'indices' list of non-negative integers (3 per triangle).",
            );
        };
        let params = crate::play::NavBakeParams {
            cell_size: optional_f32_arg(request, "cellSize"),
            cell_height: optional_f32_arg(request, "cellHeight"),
            agent_radius: optional_f32_arg(request, "agentRadius"),
            agent_height: optional_f32_arg(request, "agentHeight"),
            agent_step_height: optional_f32_arg(request, "agentStepHeight"),
            agent_max_slope_degrees: optional_f32_arg(request, "agentMaxSlopeDegrees"),
            two_sided_surfaces: request
                .arguments
                .get("twoSided")
                .and_then(EditorHostValue::as_bool),
        };
        let Some(backend) = self.play_backend.as_mut() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        match backend.bake_navmesh(&vertices, &indices, &params) {
            Ok(report) => EditorHostResponse::success(Some(nav_bake_report_value(&report))),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Navmesh bake failed: {err}"),
            ),
        }
    }
}
