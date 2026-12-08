pub(super) mod boundary;
mod custom;
pub(super) mod defaults;
pub(super) mod errors;
mod math;
pub(super) mod nodes;
mod parameters;
pub(super) mod ports;
mod textures;
mod uv_procedural;

use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_core::PortDirection;
use acacia_graph::{
    GraphCompileContext, GraphCompileError, GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId,
    NodeId as SourceNodeId, PortId as SourcePortId,
};

use crate::graph_compiler::{EdgeIR, GraphIR, NodeIR, NodeId, NodeKind};

use self::defaults::{authored_nodes_reaching_master, port_default};
use self::nodes::plan_node;
use self::parameters::{LoweredParameters, lower_parameters};
use self::ports::{port_semantic, port_type};
use super::ShaderGraphDescriptorKeys;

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
    let LoweredParameters {
        properties,
        variable_types,
    } = lower_parameters(graph, context, &mut diagnostics);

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
                    match plan.master {
                        Some(master) => master.surface_function().to_string(),
                        None => format!("n{ir_id}"),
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
                PortDirection::Input => match plan.master {
                    Some(master) => format!("{}.input[{index}]", master.surface_function()),
                    None => format!("n{ir_node}.input[{index}]"),
                },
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
        let target_symbol = match plans.get(&target.node).and_then(|plan| plan.master) {
            Some(master) => master.surface_function().to_string(),
            None => format!("n{}", target.ir_node),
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

#[cfg(test)]
#[path = "../tests/graph_authoring/lowering/mod.rs"]
mod tests;
