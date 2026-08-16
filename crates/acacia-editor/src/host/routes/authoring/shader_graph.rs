use crate::host::{host_number, host_vec4};
use crate::session::EditorSession;
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
};

impl EditorSession {
    /// Compile a shader graph from the headless authoring API into WGSL.
    #[cfg(feature = "editor-package-acacia-rendering")]
    pub(super) fn shader_graph_compile_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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
}
