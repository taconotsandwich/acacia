//! Build-time adapter from generic authored graphs to runtime Shader assets.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use acacia_graph::{
    descriptor, validate_core, DescriptorRef, GraphCompileContext, GraphCompileFailure,
    GraphCompileOutput, GraphCompiler, GraphDiagnostic, GraphDiagnostics, GraphDocument,
    GraphElementId, GraphNode, GraphValue, NodeId as SourceNodeId, PortDirection,
    PortId as SourcePortId, VariableId, VariableScope,
};

use crate::graph_compiler::{
    compile_graph, CompileError, EdgeIR, GraphIR, MasterType, NodeIR, NodeId, NodeKind, PortType,
    PropertyIR,
};

/// Canonical descriptor key for Shader Graph source documents.
pub const SHADER_GRAPH_DOMAIN_KEY: &str = "acacia.shader";
/// Version of the authored Shader Graph domain understood by this adapter.
pub const SHADER_GRAPH_DOMAIN_VERSION: u32 = 1;
/// Stable compiler implementation version used by graph compiler registries.
pub const SHADER_GRAPH_COMPILER_VERSION: &str = "shader-graph-1";

/// Stable descriptor keys used by the initial Shader Graph authoring slice.
pub struct ShaderGraphDescriptorKeys;

impl ShaderGraphDescriptorKeys {
    pub const EDGE_VALUE: &'static str = "acacia.shader.edge.value";

    pub const TYPE_FLOAT: &'static str = "acacia.shader.type.float";
    pub const TYPE_VEC2: &'static str = "acacia.shader.type.vec2";
    pub const TYPE_VEC3: &'static str = "acacia.shader.type.vec3";
    pub const TYPE_VEC4: &'static str = "acacia.shader.type.vec4";
    pub const TYPE_COLOR: &'static str = "acacia.shader.type.color";
    pub const TYPE_TEXTURE_2D: &'static str = "acacia.shader.type.texture_2d";

    pub const NODE_CONSTANT_FLOAT: &'static str = "acacia.shader.node.constant.float";
    pub const NODE_CONSTANT_VEC2: &'static str = "acacia.shader.node.constant.vec2";
    pub const NODE_CONSTANT_VEC3: &'static str = "acacia.shader.node.constant.vec3";
    pub const NODE_CONSTANT_VEC4: &'static str = "acacia.shader.node.constant.vec4";
    pub const NODE_CONSTANT_COLOR: &'static str = "acacia.shader.node.constant.color";
    pub const NODE_PARAMETER: &'static str = "acacia.shader.node.parameter";
    pub const NODE_ADD: &'static str = "acacia.shader.node.add";
    pub const NODE_SUBTRACT: &'static str = "acacia.shader.node.subtract";
    pub const NODE_MULTIPLY: &'static str = "acacia.shader.node.multiply";
    pub const NODE_DIVIDE: &'static str = "acacia.shader.node.divide";
    pub const NODE_VERTEX_UV: &'static str = "acacia.shader.node.vertex_uv";
    pub const NODE_SAMPLE_TEXTURE_2D: &'static str = "acacia.shader.node.sample_texture_2d";
    pub const NODE_OUTPUT_UNLIT: &'static str = "acacia.shader.node.output.unlit";
    pub const NODE_OUTPUT_PBR: &'static str = "acacia.shader.node.output.pbr";

    pub const PROPERTY_VALUE: &'static str = "acacia.shader.property.value";
    pub const PROPERTY_VARIABLE: &'static str = "acacia.shader.property.variable";

    pub const PORT_CONSTANT_FLOAT_VALUE: &'static str = "acacia.shader.port.constant.float.value";
    pub const PORT_CONSTANT_VEC2_VALUE: &'static str = "acacia.shader.port.constant.vec2.value";
    pub const PORT_CONSTANT_VEC3_VALUE: &'static str = "acacia.shader.port.constant.vec3.value";
    pub const PORT_CONSTANT_VEC4_VALUE: &'static str = "acacia.shader.port.constant.vec4.value";
    pub const PORT_CONSTANT_COLOR_VALUE: &'static str = "acacia.shader.port.constant.color.value";
    pub const PORT_PARAMETER_VALUE: &'static str = "acacia.shader.port.parameter.value";
    pub const PORT_ARITHMETIC_A: &'static str = "acacia.shader.port.arithmetic.a";
    pub const PORT_ARITHMETIC_B: &'static str = "acacia.shader.port.arithmetic.b";
    pub const PORT_ARITHMETIC_RESULT: &'static str = "acacia.shader.port.arithmetic.result";
    pub const PORT_VERTEX_UV_VALUE: &'static str = "acacia.shader.port.vertex_uv.value";
    pub const PORT_SAMPLE_TEXTURE: &'static str = "acacia.shader.port.sample.texture";
    pub const PORT_SAMPLE_UV: &'static str = "acacia.shader.port.sample.uv";
    pub const PORT_SAMPLE_COLOR: &'static str = "acacia.shader.port.sample.color";
    pub const PORT_UNLIT_COLOR: &'static str = "acacia.shader.port.unlit.color";
    pub const PORT_UNLIT_ALPHA: &'static str = "acacia.shader.port.unlit.alpha";
    pub const PORT_PBR_ALBEDO: &'static str = "acacia.shader.port.pbr.albedo";
    pub const PORT_PBR_NORMAL: &'static str = "acacia.shader.port.pbr.normal";
    pub const PORT_PBR_METALLIC: &'static str = "acacia.shader.port.pbr.metallic";
    pub const PORT_PBR_ROUGHNESS: &'static str = "acacia.shader.port.pbr.roughness";
    pub const PORT_PBR_EMISSION: &'static str = "acacia.shader.port.pbr.emission";
    pub const PORT_PBR_AO: &'static str = "acacia.shader.port.pbr.ao";
    pub const PORT_PBR_ALPHA: &'static str = "acacia.shader.port.pbr.alpha";
}

/// Return the canonical Shader Graph domain descriptor.
pub fn shader_graph_domain() -> DescriptorRef {
    descriptor(SHADER_GRAPH_DOMAIN_KEY).expect("static Shader Graph domain key is valid")
}

/// Compiler for generic Shader Graph authoring documents.
///
/// This adapter is build/editor-facing only. Runtime builds consume its emitted
/// WGSL bytes through the existing Shader loader and never see GraphDocument.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShaderGraphCompiler;

impl ShaderGraphCompiler {
    pub const fn new() -> Self {
        Self
    }
}

impl GraphCompiler for ShaderGraphCompiler {
    fn domain(&self) -> DescriptorRef {
        shader_graph_domain()
    }

    fn version(&self) -> &'static str {
        SHADER_GRAPH_COMPILER_VERSION
    }

    fn compile(
        &self,
        graph: &GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileFailure> {
        if graph.domain != shader_graph_domain() {
            return Err(failure(
                "graph is not a Shader Graph",
                [GraphDiagnostic::error(
                    "shader.domain_mismatch",
                    format!(
                        "expected domain '{}', found '{}'",
                        SHADER_GRAPH_DOMAIN_KEY, graph.domain.key
                    ),
                )],
            ));
        }
        if graph.domain_version != SHADER_GRAPH_DOMAIN_VERSION {
            return Err(failure(
                "unsupported Shader Graph domain version",
                [GraphDiagnostic::error(
                    "shader.domain_version",
                    format!(
                        "expected Shader Graph domain version {}, found {}",
                        SHADER_GRAPH_DOMAIN_VERSION, graph.domain_version
                    ),
                )],
            ));
        }

        let core_diagnostics = validate_core(graph);
        if core_diagnostics.has_errors() {
            return Err(GraphCompileFailure {
                message: "Shader Graph failed core validation".to_string(),
                diagnostics: core_diagnostics,
            });
        }
        for diagnostic in core_diagnostics {
            context.push_diagnostic(diagnostic);
        }

        let lowered = lower(graph)?;
        let compiled = compile_graph(&lowered.ir, &BTreeSet::new())
            .map_err(|error| compile_failure(error, &lowered))?;

        for warning in compiled.warnings {
            let mut diagnostic = GraphDiagnostic::warning("shader.compile_warning", &warning);
            if let Some(element) = warning_element(&warning, &lowered) {
                diagnostic = diagnostic.with_element(element);
            }
            context.push_diagnostic(diagnostic);
        }

        let mut output =
            GraphCompileOutput::new("acacia.shader.shader", compiled.wgsl.into_bytes());
        output.debug_symbols = lowered.debug_symbols;
        Ok(output)
    }
}

#[derive(Clone, Copy)]
enum NodeCategory {
    Constant(PortType),
    Parameter(PortType),
    Arithmetic,
    VertexUv,
    SampleTexture2D,
    OutputUnlit,
    OutputPbr,
}

struct NodePlan {
    kind: NodeKind,
    category: NodeCategory,
    master: Option<MasterType>,
}

#[derive(Clone, Copy)]
struct PortBinding {
    node: SourceNodeId,
    ir_node: NodeId,
    direction: PortDirection,
    index: u32,
}

struct LoweredGraph {
    ir: GraphIR,
    source_node_by_ir: BTreeMap<NodeId, SourceNodeId>,
    input_port_by_ir: HashMap<(NodeId, u32), SourcePortId>,
    master_ir: NodeId,
    debug_symbols: BTreeMap<GraphElementId, String>,
}

fn lower(graph: &GraphDocument) -> Result<LoweredGraph, GraphCompileFailure> {
    let mut diagnostics = GraphDiagnostics::new();
    let mut debug_symbols = BTreeMap::new();

    let mut properties = Vec::new();
    let mut variable_types = HashMap::new();
    let mut variables = graph
        .variables
        .iter()
        .filter(|variable| variable.scope == VariableScope::Input)
        .collect::<Vec<_>>();
    variables.sort_by_key(|variable| (variable.order, variable.id));

    let mut property_names = HashMap::<&str, VariableId>::new();
    let mut used_wgsl_names = HashSet::new();
    for variable in variables {
        let Some(ty) = port_type(&variable.data_type) else {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.parameter_type",
                    format!(
                        "parameter '{}' has unsupported type '{}'",
                        variable.name, variable.data_type.key
                    ),
                )
                .with_element(GraphElementId::Variable(variable.id)),
            );
            continue;
        };
        if !parameter_type_supported(ty) {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.parameter_type",
                    format!(
                        "parameter '{}' has unsupported Shader Graph type '{}'",
                        variable.name, variable.data_type.key
                    ),
                )
                .with_element(GraphElementId::Variable(variable.id)),
            );
            continue;
        }
        if let Some(first) = property_names.insert(variable.name.as_str(), variable.id) {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.duplicate_parameter",
                    format!(
                        "parameter name '{}' is already used by variable {}",
                        variable.name, first
                    ),
                )
                .with_element(GraphElementId::Variable(variable.id)),
            );
            continue;
        }

        let wgsl_name = unique_wgsl_name(&variable.name, &mut used_wgsl_names);
        debug_symbols.insert(
            GraphElementId::Variable(variable.id),
            format!("material.{wgsl_name}"),
        );
        variable_types.insert(variable.id, ty);
        properties.push(PropertyIR {
            name: variable.name.clone(),
            port_type: ty,
        });
    }

    let mut nodes = graph.nodes.iter().collect::<Vec<_>>();
    nodes.sort_by_key(|node| node.id);
    if nodes.len() > u32::MAX as usize {
        diagnostics.push(GraphDiagnostic::error(
            "shader.too_many_nodes",
            "Shader Graph exceeds the private compiler node limit",
        ));
        return Err(GraphCompileFailure {
            message: "Shader Graph lowering failed".to_string(),
            diagnostics,
        });
    }

    let mut ir_id_by_source = HashMap::new();
    let mut source_node_by_ir = BTreeMap::new();
    for (index, node) in nodes.iter().enumerate() {
        let ir_id = (index as u32) + 1;
        ir_id_by_source.insert(node.id, ir_id);
        source_node_by_ir.insert(ir_id, node.id);
    }

    let mut plans = HashMap::new();
    let mut ir_nodes = Vec::new();
    let mut masters = Vec::new();
    for node in &nodes {
        if node.kind_version != 1 {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.node_version",
                    format!(
                        "node kind '{}' version {} is unsupported; expected version 1",
                        node.kind.key, node.kind_version
                    ),
                )
                .with_element(GraphElementId::Node(node.id)),
            );
            continue;
        }
        match plan_node(node, graph, &variable_types) {
            Ok(plan) => {
                let ir_id = ir_id_by_source[&node.id];
                if let Some(master) = plan.master {
                    masters.push((node.id, ir_id, master));
                }
                debug_symbols.insert(
                    GraphElementId::Node(node.id),
                    if plan.master.is_some() {
                        "fs_main".to_string()
                    } else {
                        format!("n{ir_id}")
                    },
                );
                ir_nodes.push(NodeIR {
                    id: ir_id,
                    kind: plan.kind.clone(),
                });
                plans.insert(node.id, plan);
            }
            Err(diagnostic) => diagnostics.push(*diagnostic),
        }
    }

    match masters.as_slice() {
        [] => diagnostics.push(GraphDiagnostic::error(
            "shader.output_missing",
            "Shader Graph requires exactly one Unlit or PBR output node",
        )),
        [_] => {}
        many => {
            for (source_id, _, _) in many {
                diagnostics.push(
                    GraphDiagnostic::error(
                        "shader.output_multiple",
                        "Shader Graph has more than one output node",
                    )
                    .with_element(GraphElementId::Node(*source_id)),
                );
            }
        }
    }

    let mut port_bindings = HashMap::new();
    let mut input_port_by_ir = HashMap::new();
    let mut seen_semantics = HashSet::new();
    for node in &nodes {
        let Some(plan) = plans.get(&node.id) else {
            continue;
        };
        let ir_node = ir_id_by_source[&node.id];
        let mut ports = node.ports.iter().collect::<Vec<_>>();
        ports.sort_by_key(|port| port.id);
        for port in ports {
            let Some((direction, index, expectation)) =
                port_semantic(plan.category, port.definition.key.as_str())
            else {
                diagnostics.push(
                    GraphDiagnostic::error(
                        "shader.port_unknown",
                        format!(
                            "port definition '{}' is not valid for node kind '{}'",
                            port.definition.key, node.kind.key
                        ),
                    )
                    .with_element(GraphElementId::Port(port.id)),
                );
                continue;
            };
            if port.direction != direction {
                diagnostics.push(
                    GraphDiagnostic::error(
                        "shader.port_direction",
                        format!(
                            "port '{}' must be {:?}, found {:?}",
                            port.definition.key, direction, port.direction
                        ),
                    )
                    .with_element(GraphElementId::Port(port.id)),
                );
                continue;
            }
            let Some(actual_type) = port_type(&port.data_type) else {
                diagnostics.push(
                    GraphDiagnostic::error(
                        "shader.port_type",
                        format!("unsupported port type '{}'", port.data_type.key),
                    )
                    .with_element(GraphElementId::Port(port.id)),
                );
                continue;
            };
            if !expectation.accepts(actual_type) {
                diagnostics.push(
                    GraphDiagnostic::error(
                        "shader.port_type",
                        format!(
                            "port '{}' has incompatible type '{}'",
                            port.definition.key, port.data_type.key
                        ),
                    )
                    .with_element(GraphElementId::Port(port.id)),
                );
                continue;
            }
            let semantic_key = (node.id, direction == PortDirection::Input, index);
            if !seen_semantics.insert(semantic_key) {
                diagnostics.push(
                    GraphDiagnostic::error(
                        "shader.port_duplicate",
                        format!(
                            "node has more than one {:?} port at semantic index {}",
                            direction, index
                        ),
                    )
                    .with_element(GraphElementId::Port(port.id)),
                );
                continue;
            }

            let binding = PortBinding {
                node: node.id,
                ir_node,
                direction,
                index,
            };
            port_bindings.insert(port.id, binding);
            if direction == PortDirection::Input {
                input_port_by_ir.insert((ir_node, index), port.id);
            }
            let symbol = match direction {
                PortDirection::Output => format!("n{ir_node}"),
                PortDirection::Input if plan.master.is_some() => {
                    format!("fs_main.input[{index}]")
                }
                PortDirection::Input => format!("n{ir_node}.input[{index}]"),
            };
            debug_symbols.insert(GraphElementId::Port(port.id), symbol);
        }
    }

    let mut edges = graph.edges.iter().collect::<Vec<_>>();
    edges.sort_by_key(|edge| edge.id);
    let mut ir_edges = Vec::new();
    let mut occupied_inputs = HashMap::new();
    for edge in edges {
        if edge.kind.key.as_str() != ShaderGraphDescriptorKeys::EDGE_VALUE {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.edge_kind",
                    format!("unsupported Shader Graph edge kind '{}'", edge.kind.key),
                )
                .with_element(GraphElementId::Edge(edge.id)),
            );
            continue;
        }
        let (Some(source_port), Some(target_port)) = (edge.from.port, edge.to.port) else {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.edge_boundary",
                    "Shader Graph value edges must connect explicit ports",
                )
                .with_element(GraphElementId::Edge(edge.id)),
            );
            continue;
        };
        let Some(source) = port_bindings.get(&source_port).copied() else {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.edge_source",
                    "edge source is not a supported Shader Graph output port",
                )
                .with_element(GraphElementId::Edge(edge.id)),
            );
            continue;
        };
        let Some(target) = port_bindings.get(&target_port).copied() else {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.edge_target",
                    "edge target is not a supported Shader Graph input port",
                )
                .with_element(GraphElementId::Edge(edge.id)),
            );
            continue;
        };
        if source.node != edge.from.node
            || target.node != edge.to.node
            || source.direction != PortDirection::Output
            || target.direction != PortDirection::Input
        {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.edge_direction",
                    "Shader Graph value edges must connect output to input",
                )
                .with_element(GraphElementId::Edge(edge.id)),
            );
            continue;
        }
        if let Some(first_edge) = occupied_inputs.insert((target.ir_node, target.index), edge.id) {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.input_multiple",
                    format!(
                        "input already has incoming edge {}; Shader Graph inputs are single-valued",
                        first_edge
                    ),
                )
                .with_element(GraphElementId::Port(target_port)),
            );
            continue;
        }

        ir_edges.push(EdgeIR {
            source_node: source.ir_node,
            source_port: source.index,
            target_node: target.ir_node,
            target_port: target.index,
        });
        let target_symbol = if plans
            .get(&target.node)
            .is_some_and(|plan| plan.master.is_some())
        {
            "fs_main".to_string()
        } else {
            format!("n{}", target.ir_node)
        };
        debug_symbols.insert(
            GraphElementId::Edge(edge.id),
            format!(
                "n{} -> {target_symbol}.input[{}]",
                source.ir_node, target.index
            ),
        );
    }
    ir_edges.sort_by_key(|edge| {
        (
            edge.target_node,
            edge.target_port,
            edge.source_node,
            edge.source_port,
        )
    });

    if diagnostics.has_errors() {
        return Err(GraphCompileFailure {
            message: "Shader Graph lowering failed".to_string(),
            diagnostics,
        });
    }

    let (_, master_ir, master_type) = masters[0];
    Ok(LoweredGraph {
        ir: GraphIR {
            name: format!("ShaderGraph {}", graph.id),
            master_type,
            nodes: ir_nodes,
            edges: ir_edges,
            properties,
        },
        source_node_by_ir,
        input_port_by_ir,
        master_ir,
        debug_symbols,
    })
}

fn plan_node(
    node: &GraphNode,
    graph: &GraphDocument,
    variable_types: &HashMap<VariableId, PortType>,
) -> Result<NodePlan, Box<GraphDiagnostic>> {
    let key = node.kind.key.as_str();
    let (kind, category, master) = match key {
        ShaderGraphDescriptorKeys::NODE_CONSTANT_FLOAT => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::F64(value) => finite_f32(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite float value"))?;
            (
                NodeKind::ConstFloat(value),
                NodeCategory::Constant(PortType::Float),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_CONSTANT_VEC2 => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::Vec2(value) => finite_array2(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite vec2 value"))?;
            (
                NodeKind::ConstVec2(value),
                NodeCategory::Constant(PortType::Vec2),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_CONSTANT_VEC3 => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::Vec3(value) => finite_array3(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite vec3 value"))?;
            (
                NodeKind::ConstVec3(value),
                NodeCategory::Constant(PortType::Vec3),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_CONSTANT_VEC4 => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::Vec4(value) => finite_array4(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite vec4 value"))?;
            (
                NodeKind::ConstVec4(value),
                NodeCategory::Constant(PortType::Vec4),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_CONSTANT_COLOR => {
            let value = property(node, ShaderGraphDescriptorKeys::PROPERTY_VALUE)
                .and_then(|value| match value {
                    GraphValue::Color(value) => finite_array4(*value),
                    _ => None,
                })
                .ok_or_else(|| value_property_error(node, "expected a finite color value"))?;
            (
                NodeKind::ConstColor(value),
                NodeCategory::Constant(PortType::Color),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_PARAMETER => {
            let variable_id = match property(node, ShaderGraphDescriptorKeys::PROPERTY_VARIABLE) {
                Some(GraphValue::Variable(variable_id)) => *variable_id,
                _ => {
                    return Err(parameter_property_error(
                        node,
                        "expected a reference to an input parameter variable",
                    ));
                }
            };
            let Some(variable) = graph
                .variables
                .iter()
                .find(|variable| variable.id == variable_id)
            else {
                return Err(Box::new(
                    GraphDiagnostic::error(
                        "shader.parameter_missing",
                        format!("parameter variable {} does not exist", variable_id),
                    )
                    .with_element(GraphElementId::Node(node.id)),
                ));
            };
            if variable.scope != VariableScope::Input {
                return Err(Box::new(
                    GraphDiagnostic::error(
                        "shader.parameter_scope",
                        format!("variable '{}' is not an input parameter", variable.name),
                    )
                    .with_element(GraphElementId::Node(node.id)),
                ));
            }
            let Some(&ty) = variable_types.get(&variable_id) else {
                return Err(Box::new(
                    GraphDiagnostic::error(
                        "shader.parameter_type",
                        format!(
                            "variable '{}' has an unsupported parameter type",
                            variable.name
                        ),
                    )
                    .with_element(GraphElementId::Node(node.id)),
                ));
            };
            (
                NodeKind::Property(variable.name.clone()),
                NodeCategory::Parameter(ty),
                None,
            )
        }
        ShaderGraphDescriptorKeys::NODE_ADD => (NodeKind::Add, NodeCategory::Arithmetic, None),
        ShaderGraphDescriptorKeys::NODE_SUBTRACT => {
            (NodeKind::Subtract, NodeCategory::Arithmetic, None)
        }
        ShaderGraphDescriptorKeys::NODE_MULTIPLY => {
            (NodeKind::Multiply, NodeCategory::Arithmetic, None)
        }
        ShaderGraphDescriptorKeys::NODE_DIVIDE => {
            (NodeKind::Divide, NodeCategory::Arithmetic, None)
        }
        ShaderGraphDescriptorKeys::NODE_VERTEX_UV => {
            (NodeKind::VertexUV, NodeCategory::VertexUv, None)
        }
        ShaderGraphDescriptorKeys::NODE_SAMPLE_TEXTURE_2D => {
            (NodeKind::Sample2D, NodeCategory::SampleTexture2D, None)
        }
        ShaderGraphDescriptorKeys::NODE_OUTPUT_UNLIT => (
            NodeKind::Master,
            NodeCategory::OutputUnlit,
            Some(MasterType::Unlit),
        ),
        ShaderGraphDescriptorKeys::NODE_OUTPUT_PBR => (
            NodeKind::Master,
            NodeCategory::OutputPbr,
            Some(MasterType::Pbr),
        ),
        _ => {
            return Err(Box::new(
                GraphDiagnostic::error(
                    "shader.node_unsupported",
                    format!("unsupported Shader Graph node kind '{}'", node.kind.key),
                )
                .with_element(GraphElementId::Node(node.id)),
            ));
        }
    };
    Ok(NodePlan {
        kind,
        category,
        master,
    })
}

#[derive(Clone, Copy)]
enum PortExpectation {
    Exact(PortType),
    Numeric,
}

impl PortExpectation {
    fn accepts(self, actual: PortType) -> bool {
        match self {
            Self::Exact(expected) => actual == expected,
            Self::Numeric => matches!(
                actual,
                PortType::Float
                    | PortType::Vec2
                    | PortType::Vec3
                    | PortType::Vec4
                    | PortType::Color
            ),
        }
    }
}

fn port_semantic(
    category: NodeCategory,
    key: &str,
) -> Option<(PortDirection, u32, PortExpectation)> {
    use PortDirection::{Input, Output};
    use PortExpectation::{Exact, Numeric};

    match category {
        NodeCategory::Constant(ty) if key == constant_output_port(ty) => {
            Some((Output, 0, Exact(ty)))
        }
        NodeCategory::Parameter(ty) if key == ShaderGraphDescriptorKeys::PORT_PARAMETER_VALUE => {
            Some((Output, 0, Exact(ty)))
        }
        NodeCategory::Arithmetic => match key {
            ShaderGraphDescriptorKeys::PORT_ARITHMETIC_A => Some((Input, 0, Numeric)),
            ShaderGraphDescriptorKeys::PORT_ARITHMETIC_B => Some((Input, 1, Numeric)),
            ShaderGraphDescriptorKeys::PORT_ARITHMETIC_RESULT => Some((Output, 0, Numeric)),
            _ => None,
        },
        NodeCategory::VertexUv if key == ShaderGraphDescriptorKeys::PORT_VERTEX_UV_VALUE => {
            Some((Output, 0, Exact(PortType::Vec2)))
        }
        NodeCategory::SampleTexture2D => match key {
            ShaderGraphDescriptorKeys::PORT_SAMPLE_TEXTURE => {
                Some((Input, 0, Exact(PortType::Texture2D)))
            }
            ShaderGraphDescriptorKeys::PORT_SAMPLE_UV => Some((Input, 1, Exact(PortType::Vec2))),
            ShaderGraphDescriptorKeys::PORT_SAMPLE_COLOR => {
                Some((Output, 0, Exact(PortType::Color)))
            }
            _ => None,
        },
        NodeCategory::OutputUnlit => match key {
            ShaderGraphDescriptorKeys::PORT_UNLIT_COLOR => Some((Input, 0, Exact(PortType::Color))),
            ShaderGraphDescriptorKeys::PORT_UNLIT_ALPHA => Some((Input, 1, Exact(PortType::Float))),
            _ => None,
        },
        NodeCategory::OutputPbr => match key {
            ShaderGraphDescriptorKeys::PORT_PBR_ALBEDO => Some((Input, 0, Exact(PortType::Color))),
            ShaderGraphDescriptorKeys::PORT_PBR_NORMAL => Some((Input, 1, Exact(PortType::Vec3))),
            ShaderGraphDescriptorKeys::PORT_PBR_METALLIC => {
                Some((Input, 2, Exact(PortType::Float)))
            }
            ShaderGraphDescriptorKeys::PORT_PBR_ROUGHNESS => {
                Some((Input, 3, Exact(PortType::Float)))
            }
            ShaderGraphDescriptorKeys::PORT_PBR_EMISSION => {
                Some((Input, 4, Exact(PortType::Color)))
            }
            ShaderGraphDescriptorKeys::PORT_PBR_AO => Some((Input, 5, Exact(PortType::Float))),
            ShaderGraphDescriptorKeys::PORT_PBR_ALPHA => Some((Input, 6, Exact(PortType::Float))),
            _ => None,
        },
        _ => None,
    }
}

fn constant_output_port(ty: PortType) -> &'static str {
    match ty {
        PortType::Float => ShaderGraphDescriptorKeys::PORT_CONSTANT_FLOAT_VALUE,
        PortType::Vec2 => ShaderGraphDescriptorKeys::PORT_CONSTANT_VEC2_VALUE,
        PortType::Vec3 => ShaderGraphDescriptorKeys::PORT_CONSTANT_VEC3_VALUE,
        PortType::Vec4 => ShaderGraphDescriptorKeys::PORT_CONSTANT_VEC4_VALUE,
        PortType::Color => ShaderGraphDescriptorKeys::PORT_CONSTANT_COLOR_VALUE,
        _ => unreachable!("unsupported constant type"),
    }
}

fn port_type(reference: &DescriptorRef) -> Option<PortType> {
    match reference.key.as_str() {
        ShaderGraphDescriptorKeys::TYPE_FLOAT => Some(PortType::Float),
        ShaderGraphDescriptorKeys::TYPE_VEC2 => Some(PortType::Vec2),
        ShaderGraphDescriptorKeys::TYPE_VEC3 => Some(PortType::Vec3),
        ShaderGraphDescriptorKeys::TYPE_VEC4 => Some(PortType::Vec4),
        ShaderGraphDescriptorKeys::TYPE_COLOR => Some(PortType::Color),
        ShaderGraphDescriptorKeys::TYPE_TEXTURE_2D => Some(PortType::Texture2D),
        _ => None,
    }
}

fn parameter_type_supported(ty: PortType) -> bool {
    matches!(
        ty,
        PortType::Float
            | PortType::Vec2
            | PortType::Vec3
            | PortType::Vec4
            | PortType::Color
            | PortType::Texture2D
    )
}

fn property<'a>(node: &'a GraphNode, key: &str) -> Option<&'a GraphValue> {
    node.properties
        .iter()
        .find(|(property, _)| property.as_str() == key)
        .map(|(_, value)| value)
}

fn value_property_error(node: &GraphNode, message: &str) -> Box<GraphDiagnostic> {
    Box::new(property_diagnostic(
        node,
        ShaderGraphDescriptorKeys::PROPERTY_VALUE,
        message,
    ))
}

fn parameter_property_error(node: &GraphNode, message: &str) -> Box<GraphDiagnostic> {
    Box::new(property_diagnostic(
        node,
        ShaderGraphDescriptorKeys::PROPERTY_VARIABLE,
        message,
    ))
}

fn property_diagnostic(node: &GraphNode, key: &str, message: &str) -> GraphDiagnostic {
    let mut diagnostic = GraphDiagnostic::error("shader.node_property", message)
        .with_element(GraphElementId::Node(node.id));
    diagnostic.property = Some(descriptor(key).expect("static Shader Graph property key is valid"));
    diagnostic
}

fn finite_f32(value: f64) -> Option<f32> {
    let value = value as f32;
    value.is_finite().then_some(value)
}

fn finite_array2(value: [f64; 2]) -> Option<[f32; 2]> {
    Some([finite_f32(value[0])?, finite_f32(value[1])?])
}

fn finite_array3(value: [f64; 3]) -> Option<[f32; 3]> {
    Some([
        finite_f32(value[0])?,
        finite_f32(value[1])?,
        finite_f32(value[2])?,
    ])
}

fn finite_array4(value: [f64; 4]) -> Option<[f32; 4]> {
    Some([
        finite_f32(value[0])?,
        finite_f32(value[1])?,
        finite_f32(value[2])?,
        finite_f32(value[3])?,
    ])
}

fn unique_wgsl_name(name: &str, used: &mut HashSet<String>) -> String {
    let mut base = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    if base.is_empty() {
        base.push('_');
    }
    if base
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_digit())
    {
        base.insert(0, '_');
    }
    let mut candidate = base.clone();
    let mut suffix = 1;
    while !used.insert(candidate.clone()) {
        candidate = format!("{base}_{suffix}");
        suffix += 1;
    }
    candidate
}

fn failure(
    message: impl Into<String>,
    diagnostics: impl IntoIterator<Item = GraphDiagnostic>,
) -> GraphCompileFailure {
    let mut collected = GraphDiagnostics::new();
    collected.extend(diagnostics);
    GraphCompileFailure {
        message: message.into(),
        diagnostics: collected,
    }
}

fn compile_failure(error: CompileError, lowered: &LoweredGraph) -> GraphCompileFailure {
    let code = match &error {
        CompileError::NoMaster => "shader.compile.no_output",
        CompileError::MultipleMasters => "shader.compile.multiple_outputs",
        CompileError::CycleDetected => "shader.compile.cycle",
        CompileError::UnknownNode(_) => "shader.compile.unknown_node",
        CompileError::DuplicateNode(_) => "shader.compile.duplicate_node",
        CompileError::DuplicateEdge { .. } => "shader.compile.duplicate_input",
        CompileError::DuplicateProperty(_) => "shader.compile.duplicate_parameter",
        CompileError::Unsupported { .. } => "shader.compile.unsupported_node",
        CompileError::MissingInput { .. } => "shader.compile.missing_input",
        CompileError::IncompatibleTypes { .. } | CompileError::TypeMismatch { .. } => {
            "shader.compile.type_mismatch"
        }
        CompileError::InvalidSwizzle(_) => "shader.compile.invalid_swizzle",
        CompileError::UnknownProperty(_) => "shader.compile.unknown_parameter",
        CompileError::Validation(_) => "shader.compile.validation",
        CompileError::Preprocess(_) => "shader.compile.preprocess",
        CompileError::NagaValidation(_) => "shader.compile.wgsl",
    };
    let mut diagnostic = GraphDiagnostic::error(code, error.to_string());
    if let Some(element) = compile_error_element(&error, lowered) {
        diagnostic = diagnostic.with_element(element);
    }
    failure("Shader Graph compilation failed", [diagnostic])
}

fn compile_error_element(error: &CompileError, lowered: &LoweredGraph) -> Option<GraphElementId> {
    let node_element = |id: &NodeId| {
        lowered
            .source_node_by_ir
            .get(id)
            .copied()
            .map(GraphElementId::Node)
    };
    match error {
        CompileError::UnknownNode(id)
        | CompileError::DuplicateNode(id)
        | CompileError::Unsupported { id, .. } => node_element(id),
        CompileError::MissingInput { node, port } => lowered
            .input_port_by_ir
            .get(&(*node, *port))
            .copied()
            .map(GraphElementId::Port)
            .or_else(|| node_element(node)),
        CompileError::DuplicateEdge { target, port } => lowered
            .input_port_by_ir
            .get(&(*target, *port))
            .copied()
            .map(GraphElementId::Port)
            .or_else(|| node_element(target)),
        CompileError::TypeMismatch { port, .. } => lowered
            .input_port_by_ir
            .get(&(lowered.master_ir, *port))
            .copied()
            .map(GraphElementId::Port),
        CompileError::UnknownProperty(name) => lowered
            .ir
            .nodes
            .iter()
            .find(|node| matches!(&node.kind, NodeKind::Property(value) if value == name))
            .and_then(|node| node_element(&node.id)),
        CompileError::CycleDetected => {
            first_cycle_node(&lowered.ir).and_then(|id| node_element(&id))
        }
        CompileError::NoMaster
        | CompileError::MultipleMasters
        | CompileError::DuplicateProperty(_)
        | CompileError::IncompatibleTypes { .. }
        | CompileError::InvalidSwizzle(_)
        | CompileError::Validation(_)
        | CompileError::Preprocess(_)
        | CompileError::NagaValidation(_) => None,
    }
}

fn first_cycle_node(graph: &GraphIR) -> Option<NodeId> {
    let mut indegree = graph
        .nodes
        .iter()
        .map(|node| (node.id, 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut forward = BTreeMap::<NodeId, Vec<NodeId>>::new();
    for edge in &graph.edges {
        *indegree.get_mut(&edge.target_node)? += 1;
        forward
            .entry(edge.source_node)
            .or_default()
            .push(edge.target_node);
    }
    let mut ready = indegree
        .iter()
        .filter_map(|(&id, &degree)| (degree == 0).then_some(id))
        .collect::<BTreeSet<_>>();
    while let Some(id) = ready.pop_first() {
        for target in forward.get(&id).into_iter().flatten() {
            let degree = indegree.get_mut(target)?;
            *degree -= 1;
            if *degree == 0 {
                ready.insert(*target);
            }
        }
        indegree.remove(&id);
    }
    indegree.keys().next().copied()
}

fn warning_element(warning: &str, lowered: &LoweredGraph) -> Option<GraphElementId> {
    lowered.source_node_by_ir.iter().find_map(|(ir, source)| {
        warning
            .ends_with(&format!("(id {ir})"))
            .then_some(GraphElementId::Node(*source))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_domain_descriptor() {
        let domain = shader_graph_domain();
        assert_eq!(domain.key.as_str(), SHADER_GRAPH_DOMAIN_KEY);
        assert_eq!(domain.id, domain.key.descriptor_id());
    }

    #[test]
    fn identifier_sanitization_matches_layout_rules() {
        let mut used = HashSet::new();
        assert_eq!(unique_wgsl_name("2-D Tint", &mut used), "_2_D_Tint");
        assert_eq!(unique_wgsl_name("2 D Tint", &mut used), "_2_D_Tint_1");
    }
}
