//! Points the private compiler's errors and warnings back at the authored
//! graph elements they came from.

use std::collections::{BTreeMap, BTreeSet};

use acacia_graph::{GraphCompileError, GraphDiagnostic, GraphElementId};

use crate::graph_compiler::{CompileError, GraphIR, NodeId, NodeKind};

use super::super::failure;
use super::LoweredGraph;

pub(crate) fn compile_failure(error: CompileError, lowered: &LoweredGraph) -> GraphCompileError {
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
        CompileError::MaterialInputs(_) => "shader.compile.material_inputs",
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
        | CompileError::NagaValidation(_)
        | CompileError::MaterialInputs(_) => None,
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

pub(crate) fn warning_element(warning: &str, lowered: &LoweredGraph) -> Option<GraphElementId> {
    lowered.source_node_by_ir.iter().find_map(|(ir, source)| {
        warning
            .ends_with(&format!("(id {ir})"))
            .then_some(GraphElementId::Node(*source))
    })
}
