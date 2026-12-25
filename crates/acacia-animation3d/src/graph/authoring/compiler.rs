use std::collections::HashMap;

use acacia_graph::{
    DescriptorRef, GraphCompileContext, GraphCompileError, GraphCompileOutput, GraphCompiler, GraphDiagnostic,
    GraphDiagnostics, GraphDocument, GraphElementId, NodeId, descriptor, validate_core,
};

use crate::graph::ANIMATION_GRAPH_DOMAIN_KEY;
use crate::graph::descriptor::DescriptorCompileError;
use crate::graph::descriptor::compile_descriptor;
use crate::graph::descriptor::encode_animation_graph_descriptor;
use crate::graph::descriptor::referenced_assets;
use crate::graph::node::AnimationGraph3D;
use acacia_animation_core::{AnimationNodeId, AnimationParameterId, AnimationSlotId};

use super::document;
use super::keys::{
    ANIMATION_GRAPH_COMPILER_VERSION, ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys,
    animation_graph_domain,
};
use super::lower::{LoweredAnimationGraph, lower};

#[derive(Debug, Clone, Copy, Default)]
pub struct AnimationGraphCompiler;

impl AnimationGraphCompiler {
    pub const fn new() -> Self {
        Self
    }
}

impl GraphCompiler for AnimationGraphCompiler {
    fn domain(&self) -> DescriptorRef {
        animation_graph_domain()
    }

    fn version(&self) -> &'static str {
        ANIMATION_GRAPH_COMPILER_VERSION
    }

    fn compile(
        &self,
        graph: &GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileError> {
        let mut warnings = GraphDiagnostics::new();
        let checked = check(graph, &mut warnings);
        for diagnostic in warnings {
            context.push_diagnostic(diagnostic);
        }
        let lowered = checked?;

        let dependencies = referenced_assets(&lowered.descriptor);
        let bytes = encode_animation_graph_descriptor(&lowered.descriptor);
        let mut output = GraphCompileOutput::new("acacia.animation3d.animationgraph", bytes);
        output.dependencies = dependencies;
        Ok(output)
    }
}

/// An authored graph compiled as a build compiles it, knowing where each of its
/// runtime nodes came from.
#[derive(Debug)]
pub struct AuthoredAnimationGraph {
    pub graph: AnimationGraph3D,
    source_nodes: HashMap<u32, NodeId>,
}

impl AuthoredAnimationGraph {
    /// The authored node a runtime reading names by `source_id`.
    pub fn source_node(&self, source_id: u32) -> Option<NodeId> {
        self.source_nodes.get(&source_id).copied()
    }
}

pub fn compile_authored_animation_graph(document: &GraphDocument) -> Result<AuthoredAnimationGraph, GraphCompileError> {
    let lowered = check(document, &mut GraphDiagnostics::new())?;
    let graph = compile_descriptor(&lowered.descriptor).map_err(|error| GraphCompileError::new(error.to_string()))?;
    Ok(AuthoredAnimationGraph {
        graph,
        source_nodes: lowered
            .source_node_by_id
            .iter()
            .map(|(id, node)| (id.0, *node))
            .collect(),
    })
}

/// Everything a build checks short of encoding: the domain, the core graph
/// rules, lowering against the schema, and the runtime descriptor compiler.
/// Non-error core diagnostics go to `warnings` whatever the outcome.
pub(super) fn check(
    graph: &GraphDocument,
    warnings: &mut GraphDiagnostics,
) -> Result<LoweredAnimationGraph, GraphCompileError> {
    if graph.domain != animation_graph_domain() {
        return Err(failure(
            "graph is not an Animation Graph",
            GraphDiagnostic::error(
                "animation3d.domain_mismatch",
                format!(
                    "expected domain '{}', found '{}'",
                    ANIMATION_GRAPH_DOMAIN_KEY, graph.domain.key
                ),
            ),
        ));
    }
    if graph.domain_version != ANIMATION_GRAPH_DOMAIN_VERSION {
        return Err(failure(
            "unsupported Animation Graph domain version",
            GraphDiagnostic::error(
                "animation3d.domain_version",
                format!(
                    "Animation Graph domain: unsupported version {}; expected {}",
                    graph.domain_version, ANIMATION_GRAPH_DOMAIN_VERSION
                ),
            ),
        ));
    }

    let core_diagnostics = validate_core(graph);
    if core_diagnostics.has_errors() {
        return Err(GraphCompileError {
            message: "Animation Graph failed core validation".to_string(),
            diagnostics: core_diagnostics,
        });
    }
    warnings.extend(core_diagnostics);

    let lowered = lower(graph)?;
    compile_descriptor(&lowered.descriptor).map_err(|error| descriptor_failure(error, &lowered))?;
    document::warnings(graph, lowered.descriptor.skeleton_id, warnings);
    Ok(lowered)
}

pub(super) fn descriptor_failure(error: DescriptorCompileError, lowered: &LoweredAnimationGraph) -> GraphCompileError {
    let code = match &error {
        DescriptorCompileError::EmptyGraph => "animation3d.empty_graph",
        DescriptorCompileError::EmptyOutput => "animation3d.empty_output",
        DescriptorCompileError::DuplicateNodeId(_) => "animation3d.duplicate_node_id",
        DescriptorCompileError::DuplicateParameterId(_) => "animation3d.duplicate_parameter_id",
        DescriptorCompileError::DuplicateParameterName(_) => "animation3d.duplicate_parameter_name",
        DescriptorCompileError::DuplicateSlotId(_) => "animation3d.duplicate_slot_id",
        DescriptorCompileError::DuplicateSlotName(_) => "animation3d.duplicate_slot_name",
        DescriptorCompileError::UnknownNodeId(_) => "animation3d.unknown_node",
        DescriptorCompileError::UnknownParameterId(_) => "animation3d.unknown_parameter",
        DescriptorCompileError::UnknownSlotId(_) => "animation3d.unknown_slot",
        DescriptorCompileError::ParameterKindMismatch { .. } => "animation3d.parameter_kind_mismatch",
        DescriptorCompileError::InvalidParameterDefault { .. } => "animation3d.variable_default",
        DescriptorCompileError::CycleDetected => "animation3d.cycle",
        DescriptorCompileError::TooManyNodes { .. } => "animation3d.too_many_nodes",
        DescriptorCompileError::InvalidNodeInput { .. } => "animation3d.node_input_invalid",
        DescriptorCompileError::InvalidState { .. } => "animation3d.state_invalid",
    };
    let diagnostic = GraphDiagnostic::error(code, error.to_string());
    failure(
        "Animation Graph descriptor validation failed",
        locate(diagnostic, &error, lowered),
    )
}

/// Point a runtime compile error at the authored element behind it: nodes for
/// node errors, variables for parameter errors, and the montage node's slot
/// name for slot errors.
fn locate(
    diagnostic: GraphDiagnostic,
    error: &DescriptorCompileError,
    lowered: &LoweredAnimationGraph,
) -> GraphDiagnostic {
    let variable = |id: AnimationParameterId| {
        lowered
            .variable_by_parameter
            .get(&id)
            .map(|variable| GraphElementId::Variable(*variable))
    };
    let slot = |id: AnimationSlotId| lowered.source_node_by_slot.get(&id).copied();
    let slot_node = match error {
        DescriptorCompileError::DuplicateSlotId(id) | DescriptorCompileError::UnknownSlotId(id) => {
            slot(AnimationSlotId(*id))
        }
        DescriptorCompileError::DuplicateSlotName(name) => offending(
            lowered
                .descriptor
                .slots
                .iter()
                .map(|slot| (slot.name.as_str(), slot.id)),
            name,
        )
        .and_then(slot),
        _ => None,
    };
    if let Some(node) = slot_node {
        return diagnostic
            .with_element(GraphElementId::Node(node))
            .with_property(descriptor(Keys::PROPERTY_SLOT_NAME).expect("static slot descriptor"));
    }
    let element = match error {
        DescriptorCompileError::InvalidNodeInput { node, .. }
        | DescriptorCompileError::InvalidState { node, .. }
        | DescriptorCompileError::DuplicateNodeId(node)
        | DescriptorCompileError::UnknownNodeId(node) => lowered
            .source_node_by_id
            .get(&AnimationNodeId(*node))
            .map(|node| GraphElementId::Node(*node)),
        DescriptorCompileError::DuplicateParameterId(id)
        | DescriptorCompileError::UnknownParameterId(id)
        | DescriptorCompileError::ParameterKindMismatch { id, .. }
        | DescriptorCompileError::InvalidParameterDefault { id, .. } => variable(AnimationParameterId(*id)),
        DescriptorCompileError::DuplicateParameterName(name) => offending(
            lowered
                .descriptor
                .parameters
                .iter()
                .map(|parameter| (parameter.name.as_str(), parameter.id)),
            name,
        )
        .and_then(variable),
        _ => None,
    };
    match element {
        Some(element) => diagnostic.with_element(element),
        None => diagnostic,
    }
}

/// The entry the runtime rejects for `name`: a blank name fails at its first
/// use, a repeated name at its second.
fn offending<'a, T>(entries: impl Iterator<Item = (&'a str, T)>, name: &str) -> Option<T> {
    let occurrence = usize::from(!name.trim().is_empty());
    entries
        .filter(|(candidate, _)| *candidate == name)
        .map(|(_, id)| id)
        .nth(occurrence)
}

fn failure(message: impl Into<String>, diagnostic: GraphDiagnostic) -> GraphCompileError {
    let mut diagnostics = GraphDiagnostics::new();
    diagnostics.push(diagnostic);
    GraphCompileError {
        message: message.into(),
        diagnostics,
    }
}
