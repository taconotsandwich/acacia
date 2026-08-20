//! Graph compiler: AST → flat Vec<GraphNode>.

use std::collections::HashMap;

use thiserror::Error;

use acacia_core::AssetId;

use crate::graph::ast::{AstParameterType, GraphAst, NodeId};
use crate::graph::node::*;
use crate::graph::parameter::ParameterLayout;
use crate::pose::BoneMask;

mod emit;
mod parse;
mod resolve;

use emit::emit_node;
use parse::*;
use resolve::*;

#[derive(Debug, Error)]
pub enum CompileError {
    #[error("empty graph: no nodes")]
    EmptyGraph,
    #[error("no output node found")]
    NoOutput,
    #[error("multiple output nodes found")]
    MultipleOutputs,
    #[error("cycle detected in graph")]
    CycleDetected,
    #[error("type mismatch: {0}")]
    TypeMismatch(String),
    #[error("unknown node type: {0}")]
    UnknownNodeType(String),
    #[error("missing property '{property}' on node {node_id} (type: {node_type})")]
    MissingProperty {
        node_id: NodeId,
        node_type: String,
        property: String,
    },
    #[error("invalid property '{property}' on node {node_id} (type: {node_type}): {reason}")]
    InvalidProperty {
        node_id: NodeId,
        node_type: String,
        property: String,
        reason: String,
    },
    #[error("unknown parameter '{0}'")]
    UnknownParameter(String),
    #[error("unconnected input port '{port}' on node {node_id}")]
    UnconnectedInput { node_id: NodeId, port: String },
}

/// Compile a graph AST into a flat evaluated graph.
///
/// Steps: validate → topological sort → allocate state → allocate pose slots → emit nodes.
pub fn compile(ast: &GraphAst) -> Result<AnimationGraph, CompileError> {
    if ast.nodes.is_empty() {
        return Err(CompileError::EmptyGraph);
    }

    // Verify exactly one Output node exists.
    let output_count = ast.nodes.iter().filter(|n| n.node_type == "Output").count();
    if output_count == 0 {
        return Err(CompileError::NoOutput);
    }
    if output_count > 1 {
        return Err(CompileError::MultipleOutputs);
    }

    // Build parameter layout from AST parameters.
    let layout = build_parameter_layout(ast);

    // Build adjacency lists (forward: from→[to], reverse: to→[from]).
    let (forward, reverse) = build_adjacency(ast);

    // Topological sort (Kahn's algorithm).
    let sorted_ids = topological_sort(ast, &forward, &reverse)?;

    // Assign a pose slot index to each node (its output slot).
    let (slot_map, max_slots) = assign_pose_slots(&sorted_ids, ast);

    // Build a map of connections: (to_node, to_port) → (from_node, from_port).
    let input_map = build_input_map(ast);

    // Assign state blob offsets for stateful nodes and emit GraphNode variants.
    let mut state_offset: u32 = 0;
    let mut nodes = Vec::new();
    let mut clip_refs = Vec::new();
    let mut metadata = Vec::new();

    let node_by_id: HashMap<NodeId, &crate::graph::ast::AstNode> =
        ast.nodes.iter().map(|n| (n.id, n)).collect();

    for &node_id in &sorted_ids {
        let ast_node = node_by_id[&node_id];
        let out_slot = slot_map[&node_id];

        let graph_node = emit_node(
            ast_node,
            out_slot,
            &slot_map,
            &input_map,
            &layout,
            &mut state_offset,
            &mut clip_refs,
        )?;

        metadata.push(StateDebugInfo {
            node_name: ast_node
                .properties
                .get("name")
                .cloned()
                .unwrap_or_else(|| format!("{}_{}", ast_node.node_type, ast_node.id)),
            editor_position: ast_node.position,
            node_type: ast_node.node_type.clone(),
        });

        nodes.push(graph_node);
    }

    Ok(AnimationGraph {
        skeleton_id: ast.skeleton_id,
        nodes,
        parameter_layout: layout,
        clip_references: clip_refs,
        max_concurrent_poses: max_slots,
        state_size: state_offset,
        state_metadata: metadata,
    })
}

#[cfg(test)]
#[path = "../tests/graph/compiler/mod.rs"]
mod tests;
