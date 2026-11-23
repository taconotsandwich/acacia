mod custom;
mod defaults;
mod nodes;
mod ports;
mod textures;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use acacia_core::{PortDirection, VariableScope};
use acacia_graph::{
    GraphCompileContext, GraphCompileError, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId,
    NodeId as SourceNodeId, PortId as SourcePortId, VariableId,
};

use crate::graph_compiler::{CompileError, EdgeIR, GraphIR, NodeIR, NodeId, NodeKind, PropertyIR};

use self::defaults::{authored_nodes_reaching_master, port_default, property_default};
use self::nodes::{parameter_type_supported, plan_node};
use self::ports::{port_semantic, port_type};
use super::{ShaderGraphDescriptorKeys, failure};

#[derive(Clone, Copy)]
struct PortBinding {
    node: SourceNodeId,
    ir_node: NodeId,
    direction: PortDirection,
    index: u32,
}

struct PendingPortDefault {
    source_port: SourcePortId,
    target_node: NodeId,
    target_port: u32,
    kind: NodeKind,
}

pub(super) struct LoweredGraph {
    pub(super) ir: GraphIR,
    source_node_by_ir: BTreeMap<NodeId, SourceNodeId>,
    input_port_by_ir: HashMap<(NodeId, u32), SourcePortId>,
    master_ir: NodeId,
    pub(super) debug_symbols: BTreeMap<GraphElementId, String>,
}

pub(super) fn lower(
    graph: &GraphDocument,
    context: &mut GraphCompileContext<'_>,
) -> Result<LoweredGraph, GraphCompileError> {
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
        debug_symbols.insert(GraphElementId::Variable(variable.id), format!("material.{wgsl_name}"));
        let default_value = match property_default(variable, ty, context) {
            Ok(default_value) => default_value,
            Err(diagnostic) => {
                diagnostics.push(*diagnostic);
                None
            }
        };
        let texture_color_space = match textures::color_space(variable, ty) {
            Ok(color_space) => color_space,
            Err(diagnostic) => {
                diagnostics.push(*diagnostic);
                continue;
            }
        };
        variable_types.insert(variable.id, ty);
        properties.push(PropertyIR {
            name: variable.name.clone(),
            port_type: ty,
            default_value,
            texture_color_space,
        });
    }

    let mut nodes = graph.nodes.iter().collect::<Vec<_>>();
    nodes.sort_by_key(|node| node.id);
    if nodes.len() > u32::MAX as usize {
        diagnostics.push(GraphDiagnostic::error(
            "shader.too_many_nodes",
            "Shader Graph exceeds the private compiler node limit",
        ));
        return Err(GraphCompileError {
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
        if node.kind_version != acacia_graph::BUILTIN_NODE_KIND_VERSION {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.node_version",
                    format!(
                        "node kind '{}': unsupported version {}; expected {}",
                        node.kind.key,
                        node.kind_version,
                        acacia_graph::BUILTIN_NODE_KIND_VERSION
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
                    GraphDiagnostic::error("shader.output_multiple", "Shader Graph has more than one output node")
                        .with_element(GraphElementId::Node(*source_id)),
                );
            }
        }
    }

    let mut port_bindings = HashMap::new();
    let mut input_port_by_ir = HashMap::new();
    let mut pending_port_defaults = Vec::new();
    let mut seen_semantics = HashSet::new();
    for node in &nodes {
        let Some(plan) = plans.get(&node.id) else {
            continue;
        };
        let ir_node = ir_id_by_source[&node.id];
        let mut ports = node.ports.iter().collect::<Vec<_>>();
        ports.sort_by_key(|port| port.id);
        for port in ports {
            let Some((direction, index, expectation)) = port_semantic(plan.category, node, port) else {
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

            match port_default(port, actual_type) {
                Ok(Some(kind)) => pending_port_defaults.push(PendingPortDefault {
                    source_port: port.id,
                    target_node: ir_node,
                    target_port: index,
                    kind,
                }),
                Ok(None) => {}
                Err(diagnostic) => diagnostics.push(*diagnostic),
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
        let target_symbol = if plans.get(&target.node).is_some_and(|plan| plan.master.is_some()) {
            "fs_main".to_string()
        } else {
            format!("n{}", target.ir_node)
        };
        debug_symbols.insert(
            GraphElementId::Edge(edge.id),
            format!("n{} -> {target_symbol}.input[{}]", source.ir_node, target.index),
        );
    }

    let live_default_targets = masters
        .first()
        .map(|(_, master, _)| authored_nodes_reaching_master(*master, &ir_edges))
        .unwrap_or_default();
    let mut next_default_node = u32::try_from(nodes.len())
        .expect("node count was checked")
        .checked_add(1);
    for pending in pending_port_defaults {
        if !live_default_targets.contains(&pending.target_node)
            || occupied_inputs.contains_key(&(pending.target_node, pending.target_port))
        {
            continue;
        }
        let Some(node_id) = next_default_node else {
            diagnostics.push(
                GraphDiagnostic::error(
                    "shader.too_many_nodes",
                    "Shader Graph port defaults exceed the private compiler node limit",
                )
                .with_element(GraphElementId::Port(pending.source_port)),
            );
            break;
        };
        next_default_node = node_id.checked_add(1);
        ir_nodes.push(NodeIR {
            id: node_id,
            kind: pending.kind,
        });
        ir_edges.push(EdgeIR {
            source_node: node_id,
            source_port: 0,
            target_node: pending.target_node,
            target_port: pending.target_port,
        });
    }
    ir_edges.sort_by_key(|edge| (edge.target_node, edge.target_port, edge.source_node, edge.source_port));

    if diagnostics.has_errors() {
        return Err(GraphCompileError {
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
    if base.chars().next().is_some_and(|character| character.is_ascii_digit()) {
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

pub(super) fn compile_failure(error: CompileError, lowered: &LoweredGraph) -> GraphCompileError {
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
        CompileError::IncompatibleTypes { .. } | CompileError::TypeMismatch { .. } => "shader.compile.type_mismatch",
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
    let node_element = |id: &NodeId| lowered.source_node_by_ir.get(id).copied().map(GraphElementId::Node);
    match error {
        CompileError::UnknownNode(id) | CompileError::DuplicateNode(id) | CompileError::Unsupported { id, .. } => {
            node_element(id)
        }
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
        CompileError::CycleDetected => first_cycle_node(&lowered.ir).and_then(|id| node_element(&id)),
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
        forward.entry(edge.source_node).or_default().push(edge.target_node);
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

pub(super) fn warning_element(warning: &str, lowered: &LoweredGraph) -> Option<GraphElementId> {
    lowered.source_node_by_ir.iter().find_map(|(ir, source)| {
        warning
            .ends_with(&format!("(id {ir})"))
            .then_some(GraphElementId::Node(*source))
    })
}

#[cfg(test)]
#[path = "../tests/graph_authoring/lowering/mod.rs"]
mod tests;
