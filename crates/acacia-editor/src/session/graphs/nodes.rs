use super::*;

impl EditorSession {
    pub fn create_graph_node(
        &mut self,
        kind: &str,
        x: f32,
        y: f32,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        if !x.is_finite() || !y.is_finite() {
            return (
                self.report_graph_error(
                    "Graph node create failed",
                    GraphAuthoringError::InvalidEdit(
                        "node position must contain finite values".to_string(),
                    ),
                ),
                None,
            );
        }
        let Some(session) = self.graph.session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph node create failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
                None,
            );
        };
        let document = session.source().graph();
        let node = match node_for_domain(document.domain.key.as_str(), kind, [x, y]) {
            Ok(node) => node,
            Err(error) => {
                return (
                    self.report_graph_error("Graph node create failed", error),
                    None,
                );
            }
        };
        let created_id = node.id;
        let result = self.apply_graph_commands(
            format!("Create Graph node {kind}"),
            vec![GraphCommand::CreateNode { node }],
        );
        if result.0.is_success() {
            let _ = self.select_graph_element(Some(GraphElementId::Node(created_id)), false);
        }
        result
    }

    pub fn move_graph_node(
        &mut self,
        id: &str,
        x: f32,
        y: f32,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match id.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph node move failed",
                        GraphAuthoringError::InvalidElementId(id.to_string()),
                    ),
                    None,
                );
            }
        };
        if !x.is_finite() || !y.is_finite() {
            return (
                self.report_graph_error(
                    "Graph node move failed",
                    GraphAuthoringError::InvalidEdit(
                        "node position must contain finite values".to_string(),
                    ),
                ),
                None,
            );
        }
        self.move_graph_nodes(
            format!("Move Graph node {node}"),
            BTreeMap::from([(node, [x, y])]),
        )
    }
}
fn node_for_domain(
    domain: &str,
    kind: &str,
    position: [f32; 2],
) -> Result<GraphNode, GraphAuthoringError> {
    if kind.trim().is_empty() {
        return Err(GraphAuthoringError::InvalidEdit(
            "node kind cannot be empty".to_string(),
        ));
    }
    if domain == "acacia.shader" {
        #[cfg(feature = "editor-package-acacia-rendering")]
        return shader_graph_node(kind, position);
        #[cfg(not(feature = "editor-package-acacia-rendering"))]
        return Err(GraphAuthoringError::InvalidEdit(
            "Shader Graph node creation requires the acacia-rendering package".to_string(),
        ));
    }
    let kind = descriptor(kind).map_err(|error| {
        GraphAuthoringError::InvalidEdit(format!(
            "'{kind}' is not a valid node descriptor key: {error}"
        ))
    })?;
    Ok(GraphNode {
        id: NodeId::new(),
        kind,
        kind_version: 1,
        position,
        authored_size: None,
        parent: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    })
}

#[cfg(feature = "editor-package-acacia-rendering")]
fn shader_graph_node(
    requested_kind: &str,
    position: [f32; 2],
) -> Result<GraphNode, GraphAuthoringError> {
    use acacia_shader::ShaderGraphDescriptorKeys as Keys;

    let kind = match requested_kind {
        "constant-float" | Keys::NODE_CONSTANT_FLOAT => Keys::NODE_CONSTANT_FLOAT,
        "constant-vec2" | Keys::NODE_CONSTANT_VEC2 => Keys::NODE_CONSTANT_VEC2,
        "constant-vec3" | Keys::NODE_CONSTANT_VEC3 => Keys::NODE_CONSTANT_VEC3,
        "constant-vec4" | Keys::NODE_CONSTANT_VEC4 => Keys::NODE_CONSTANT_VEC4,
        "constant-color" | Keys::NODE_CONSTANT_COLOR => Keys::NODE_CONSTANT_COLOR,
        "add" | Keys::NODE_ADD => Keys::NODE_ADD,
        "subtract" | Keys::NODE_SUBTRACT => Keys::NODE_SUBTRACT,
        "multiply" | Keys::NODE_MULTIPLY => Keys::NODE_MULTIPLY,
        "divide" | Keys::NODE_DIVIDE => Keys::NODE_DIVIDE,
        "vertex-uv" | Keys::NODE_VERTEX_UV => Keys::NODE_VERTEX_UV,
        "sample-texture-2d" | Keys::NODE_SAMPLE_TEXTURE_2D => Keys::NODE_SAMPLE_TEXTURE_2D,
        "output-unlit" | Keys::NODE_OUTPUT_UNLIT => Keys::NODE_OUTPUT_UNLIT,
        "output-pbr" | Keys::NODE_OUTPUT_PBR => Keys::NODE_OUTPUT_PBR,
        "parameter" | Keys::NODE_PARAMETER => {
            return Err(GraphAuthoringError::InvalidEdit(
                "create a parameter variable before creating its parameter node".to_string(),
            ));
        }
        _ => {
            return Err(GraphAuthoringError::InvalidEdit(format!(
                "unsupported Shader Graph node kind '{requested_kind}'"
            )));
        }
    };

    let mut node = GraphNode {
        id: NodeId::new(),
        kind: graph_descriptor(kind),
        kind_version: 1,
        position,
        authored_size: None,
        parent: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    let value_property = graph_descriptor(Keys::PROPERTY_VALUE).key;
    match kind {
        Keys::NODE_CONSTANT_FLOAT => {
            node.properties.insert(value_property, GraphValue::F64(0.0));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_FLOAT_VALUE,
                PortDirection::Output,
                Keys::TYPE_FLOAT,
                0,
            ));
        }
        Keys::NODE_CONSTANT_VEC2 => {
            node.properties
                .insert(value_property, GraphValue::Vec2([0.0, 0.0]));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_VEC2_VALUE,
                PortDirection::Output,
                Keys::TYPE_VEC2,
                0,
            ));
        }
        Keys::NODE_CONSTANT_VEC3 => {
            node.properties
                .insert(value_property, GraphValue::Vec3([0.0, 0.0, 0.0]));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_VEC3_VALUE,
                PortDirection::Output,
                Keys::TYPE_VEC3,
                0,
            ));
        }
        Keys::NODE_CONSTANT_VEC4 => {
            node.properties
                .insert(value_property, GraphValue::Vec4([0.0, 0.0, 0.0, 0.0]));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_VEC4_VALUE,
                PortDirection::Output,
                Keys::TYPE_VEC4,
                0,
            ));
        }
        Keys::NODE_CONSTANT_COLOR => {
            node.properties
                .insert(value_property, GraphValue::Color([1.0, 1.0, 1.0, 1.0]));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_COLOR_VALUE,
                PortDirection::Output,
                Keys::TYPE_COLOR,
                0,
            ));
        }
        Keys::NODE_ADD | Keys::NODE_SUBTRACT | Keys::NODE_MULTIPLY | Keys::NODE_DIVIDE => {
            node.ports.extend([
                shader_port(
                    Keys::PORT_ARITHMETIC_A,
                    PortDirection::Input,
                    Keys::TYPE_FLOAT,
                    0,
                ),
                shader_port(
                    Keys::PORT_ARITHMETIC_B,
                    PortDirection::Input,
                    Keys::TYPE_FLOAT,
                    1,
                ),
                shader_port(
                    Keys::PORT_ARITHMETIC_RESULT,
                    PortDirection::Output,
                    Keys::TYPE_FLOAT,
                    2,
                ),
            ]);
        }
        Keys::NODE_VERTEX_UV => node.ports.push(shader_port(
            Keys::PORT_VERTEX_UV_VALUE,
            PortDirection::Output,
            Keys::TYPE_VEC2,
            0,
        )),
        Keys::NODE_SAMPLE_TEXTURE_2D => node.ports.extend([
            shader_port(
                Keys::PORT_SAMPLE_TEXTURE,
                PortDirection::Input,
                Keys::TYPE_TEXTURE_2D,
                0,
            ),
            shader_port(
                Keys::PORT_SAMPLE_UV,
                PortDirection::Input,
                Keys::TYPE_VEC2,
                1,
            ),
            shader_port(
                Keys::PORT_SAMPLE_COLOR,
                PortDirection::Output,
                Keys::TYPE_COLOR,
                2,
            ),
        ]),
        Keys::NODE_OUTPUT_UNLIT => node.ports.extend([
            shader_port(
                Keys::PORT_UNLIT_COLOR,
                PortDirection::Input,
                Keys::TYPE_COLOR,
                0,
            ),
            shader_port(
                Keys::PORT_UNLIT_ALPHA,
                PortDirection::Input,
                Keys::TYPE_FLOAT,
                1,
            ),
        ]),
        Keys::NODE_OUTPUT_PBR => node.ports.extend([
            shader_port(
                Keys::PORT_PBR_ALBEDO,
                PortDirection::Input,
                Keys::TYPE_COLOR,
                0,
            ),
            shader_port(
                Keys::PORT_PBR_NORMAL,
                PortDirection::Input,
                Keys::TYPE_VEC3,
                1,
            ),
            shader_port(
                Keys::PORT_PBR_METALLIC,
                PortDirection::Input,
                Keys::TYPE_FLOAT,
                2,
            ),
            shader_port(
                Keys::PORT_PBR_ROUGHNESS,
                PortDirection::Input,
                Keys::TYPE_FLOAT,
                3,
            ),
            shader_port(
                Keys::PORT_PBR_EMISSION,
                PortDirection::Input,
                Keys::TYPE_COLOR,
                4,
            ),
            shader_port(Keys::PORT_PBR_AO, PortDirection::Input, Keys::TYPE_FLOAT, 5),
            shader_port(
                Keys::PORT_PBR_ALPHA,
                PortDirection::Input,
                Keys::TYPE_FLOAT,
                6,
            ),
        ]),
        _ => unreachable!("Shader Graph node kind was matched above"),
    }
    Ok(node)
}

#[cfg(feature = "editor-package-acacia-rendering")]
fn shader_port(
    definition: &str,
    direction: PortDirection,
    data_type: &str,
    order: i32,
) -> GraphPort {
    GraphPort {
        id: PortId::new(),
        definition: graph_descriptor(definition),
        direction,
        data_type: graph_descriptor(data_type),
        capacity: match direction {
            PortDirection::Input => PortCapacity::Single,
            PortDirection::Output => PortCapacity::Multi,
        },
        default_value: None,
        order,
        extensions: Default::default(),
    }
}

#[cfg(feature = "editor-package-acacia-rendering")]
fn graph_descriptor(key: &str) -> acacia_graph::DescriptorRef {
    descriptor(key).expect("static Shader Graph descriptor is valid")
}
