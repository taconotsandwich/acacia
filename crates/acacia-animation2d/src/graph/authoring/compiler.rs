//! [`acacia_graph::GraphCompiler`] for `"acacia.animation2d"` graphs.

use std::collections::HashMap;

use acacia_animation_core::{AnimationNodeId, AnimationParameterId, AnimationSlotId};
use acacia_core::{Asset, AssetId};
use acacia_graph::{
    DescriptorRef, GraphCompileContext, GraphCompileError, GraphCompileOutput, GraphCompiler, GraphDiagnostic,
    GraphDiagnostics, GraphDocument, GraphElementId, NodeId, descriptor, validate_core,
};

use crate::graph::ANIMATION_GRAPH_2D_DOMAIN_KEY;
use crate::graph::descriptor::{
    DescriptorCompileError2D, compile_descriptor_2d, encode_animation_graph_2d_descriptor, referenced_assets_2d,
};
use crate::graph::node::AnimationGraph2D;

use super::keys::{
    ANIMATION_GRAPH_2D_COMPILER_VERSION, ANIMATION_GRAPH_2D_DOMAIN_VERSION, AnimationGraph2DDescriptorKeys as Keys,
    animation_graph_2d_domain,
};
use super::lower::{LoweredAnimationGraph2D, lower};

#[derive(Debug, Clone, Copy, Default)]
pub struct AnimationGraph2DCompiler;

impl AnimationGraph2DCompiler {
    pub const fn new() -> Self {
        Self
    }
}

impl GraphCompiler for AnimationGraph2DCompiler {
    fn domain(&self) -> DescriptorRef {
        animation_graph_2d_domain()
    }

    fn version(&self) -> &'static str {
        ANIMATION_GRAPH_2D_COMPILER_VERSION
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
        let dependencies = referenced_assets_2d(&lowered.descriptor);
        let bytes = encode_animation_graph_2d_descriptor(&lowered.descriptor);
        let mut output = GraphCompileOutput::new(AnimationGraph2D::TYPE_NAME, bytes);
        output.dependencies = dependencies;
        Ok(output)
    }
}

/// Authored graph compiled alongside its source node map.
#[derive(Debug)]
pub struct AuthoredAnimationGraph2D {
    pub graph: AnimationGraph2D,
    source_nodes: HashMap<u32, NodeId>,
}

impl AuthoredAnimationGraph2D {
    pub fn source_node(&self, source_id: u32) -> Option<NodeId> {
        self.source_nodes.get(&source_id).copied()
    }
}

pub fn compile_authored_animation_graph_2d(
    document: &GraphDocument,
) -> Result<AuthoredAnimationGraph2D, GraphCompileError> {
    let lowered = check(document, &mut GraphDiagnostics::new())?;
    let graph = compile_descriptor_2d(&lowered.descriptor).map_err(|err| GraphCompileError::new(err.to_string()))?;
    Ok(AuthoredAnimationGraph2D {
        graph,
        source_nodes: lowered
            .source_node_by_id
            .iter()
            .map(|(id, node)| (id.0, *node))
            .collect(),
    })
}

pub(super) fn check(
    graph: &GraphDocument,
    warnings: &mut GraphDiagnostics,
) -> Result<LoweredAnimationGraph2D, GraphCompileError> {
    if graph.domain != animation_graph_2d_domain() {
        return Err(failure(
            "graph is not a 2D Animation Graph",
            GraphDiagnostic::error(
                "animation2d.domain_mismatch",
                format!(
                    "expected domain '{}', found '{}'",
                    ANIMATION_GRAPH_2D_DOMAIN_KEY, graph.domain.key
                ),
            ),
        ));
    }
    if graph.domain_version != ANIMATION_GRAPH_2D_DOMAIN_VERSION {
        return Err(failure(
            "unsupported 2D Animation Graph domain version",
            GraphDiagnostic::error(
                "animation2d.domain_version",
                format!(
                    "2D Animation Graph domain: unsupported version {}; expected {}",
                    graph.domain_version, ANIMATION_GRAPH_2D_DOMAIN_VERSION
                ),
            ),
        ));
    }

    let core_diagnostics = validate_core(graph);
    if core_diagnostics.has_errors() {
        return Err(GraphCompileError {
            message: "2D Animation Graph failed core validation".to_string(),
            diagnostics: core_diagnostics,
        });
    }
    warnings.extend(core_diagnostics);

    let lowered = lower(graph)?;
    compile_descriptor_2d(&lowered.descriptor).map_err(|error| descriptor_failure(error, &lowered))?;
    if lowered.descriptor.skeleton_id == AssetId::NIL {
        warnings.push(GraphDiagnostic::warning(
            "animation2d.skeleton_unset",
            "2D Animation Graph names no Skeleton2D asset",
        ));
    }
    Ok(lowered)
}

fn descriptor_failure(error: DescriptorCompileError2D, lowered: &LoweredAnimationGraph2D) -> GraphCompileError {
    let code = match &error {
        DescriptorCompileError2D::EmptyGraph => "animation2d.empty_graph",
        DescriptorCompileError2D::EmptyOutput => "animation2d.empty_output",
        DescriptorCompileError2D::DuplicateNodeId(_) => "animation2d.duplicate_node_id",
        DescriptorCompileError2D::DuplicateParameterId(_) => "animation2d.duplicate_parameter_id",
        DescriptorCompileError2D::DuplicateParameterName(_) => "animation2d.duplicate_parameter_name",
        DescriptorCompileError2D::DuplicateSlotId(_) => "animation2d.duplicate_slot_id",
        DescriptorCompileError2D::DuplicateSlotName(_) => "animation2d.duplicate_slot_name",
        DescriptorCompileError2D::UnknownNodeId(_) => "animation2d.unknown_node",
        DescriptorCompileError2D::UnknownParameterId(_) => "animation2d.unknown_parameter",
        DescriptorCompileError2D::UnknownSlotId(_) => "animation2d.unknown_slot",
        DescriptorCompileError2D::ParameterKindMismatch { .. } => "animation2d.parameter_kind_mismatch",
        DescriptorCompileError2D::InvalidParameterDefault { .. } => "animation2d.variable_default",
        DescriptorCompileError2D::CycleDetected => "animation2d.cycle",
        DescriptorCompileError2D::TooManyNodes { .. } => "animation2d.too_many_nodes",
        DescriptorCompileError2D::TooManyParameters { .. } => "animation2d.too_many_parameters",
        DescriptorCompileError2D::TooManySlots { .. } => "animation2d.too_many_slots",
        DescriptorCompileError2D::StateBudgetExceeded => "animation2d.state_budget_exceeded",
        DescriptorCompileError2D::InvalidNodeInput { .. } => "animation2d.node_input_invalid",
        DescriptorCompileError2D::InvalidState { .. } => "animation2d.state_invalid",
    };
    let diagnostic = GraphDiagnostic::error(code, error.to_string());
    failure(
        "2D Animation Graph descriptor validation failed",
        locate(diagnostic, &error, lowered),
    )
}

fn locate(
    diagnostic: GraphDiagnostic,
    error: &DescriptorCompileError2D,
    lowered: &LoweredAnimationGraph2D,
) -> GraphDiagnostic {
    let slot_node = match error {
        DescriptorCompileError2D::DuplicateSlotId(id) | DescriptorCompileError2D::UnknownSlotId(id) => {
            lowered.source_node_by_slot.get(&AnimationSlotId(*id)).copied()
        }
        _ => None,
    };
    if let Some(node) = slot_node {
        return diagnostic
            .with_element(GraphElementId::Node(node))
            .with_property(descriptor(Keys::PROPERTY_SLOT_NAME).expect("static slot descriptor"));
    }
    let element = match error {
        DescriptorCompileError2D::InvalidNodeInput { node, .. }
        | DescriptorCompileError2D::InvalidState { node, .. }
        | DescriptorCompileError2D::DuplicateNodeId(node)
        | DescriptorCompileError2D::UnknownNodeId(node) => lowered
            .source_node_by_id
            .get(&AnimationNodeId(*node))
            .map(|n| GraphElementId::Node(*n)),
        DescriptorCompileError2D::DuplicateParameterId(id)
        | DescriptorCompileError2D::UnknownParameterId(id)
        | DescriptorCompileError2D::ParameterKindMismatch { id, .. }
        | DescriptorCompileError2D::InvalidParameterDefault { id, .. } => lowered
            .variable_by_parameter
            .get(&AnimationParameterId(*id))
            .map(|v| GraphElementId::Variable(*v)),
        _ => None,
    };
    match element {
        Some(el) => diagnostic.with_element(el),
        None => diagnostic,
    }
}

fn failure(message: impl Into<String>, diagnostic: GraphDiagnostic) -> GraphCompileError {
    let mut diagnostics = GraphDiagnostics::new();
    diagnostics.push(diagnostic);
    GraphCompileError {
        message: message.into(),
        diagnostics,
    }
}
