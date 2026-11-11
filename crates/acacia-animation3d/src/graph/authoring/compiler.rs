use acacia_graph::{
    DescriptorRef, GraphCompileContext, GraphCompileFailure, GraphCompileOutput, GraphCompiler,
    GraphDiagnostic, GraphDiagnostics, GraphDocument, GraphElementId, validate_core,
};

use crate::graph::descriptor::{
    DescriptorCompileError, compile_descriptor, encode_animation_graph_descriptor,
    referenced_assets,
};

use super::keys::{
    ANIMATION_GRAPH_COMPILER_VERSION, ANIMATION_GRAPH_DOMAIN_KEY, ANIMATION_GRAPH_DOMAIN_VERSION,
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
    ) -> Result<GraphCompileOutput, GraphCompileFailure> {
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
            return Err(GraphCompileFailure {
                message: "Animation Graph failed core validation".to_string(),
                diagnostics: core_diagnostics,
            });
        }
        for diagnostic in core_diagnostics {
            context.push_diagnostic(diagnostic);
        }

        let lowered = lower(graph)?;
        compile_descriptor(&lowered.descriptor)
            .map_err(|error| descriptor_failure(error, &lowered))?;

        let dependencies = referenced_assets(&lowered.descriptor);
        let bytes = encode_animation_graph_descriptor(&lowered.descriptor);
        let mut output = GraphCompileOutput::new("acacia.animation3d.animationgraph", bytes);
        output.dependencies = dependencies;
        Ok(output)
    }
}

fn descriptor_failure(
    error: DescriptorCompileError,
    lowered: &LoweredAnimationGraph,
) -> GraphCompileFailure {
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
        DescriptorCompileError::ParameterKindMismatch { .. } => {
            "animation3d.parameter_kind_mismatch"
        }
        DescriptorCompileError::CycleDetected => "animation3d.cycle",
        DescriptorCompileError::InvalidNodeInput { .. } => "animation3d.node_input_invalid",
        DescriptorCompileError::InvalidState { .. } => "animation3d.state_invalid",
    };
    let mut diagnostic = GraphDiagnostic::error(code, error.to_string());
    let node_id = match &error {
        DescriptorCompileError::InvalidNodeInput { node, .. }
        | DescriptorCompileError::InvalidState { node, .. }
        | DescriptorCompileError::DuplicateNodeId(node)
        | DescriptorCompileError::UnknownNodeId(node) => Some(*node),
        _ => None,
    };
    if let Some(source) = node_id.and_then(|id| {
        lowered
            .source_node_by_id
            .get(&crate::graph::descriptor::AnimationNodeId(id))
    }) {
        diagnostic = diagnostic.with_element(GraphElementId::Node(*source));
    }
    failure("Animation Graph descriptor validation failed", diagnostic)
}

fn failure(message: impl Into<String>, diagnostic: GraphDiagnostic) -> GraphCompileFailure {
    let mut diagnostics = GraphDiagnostics::new();
    diagnostics.push(diagnostic);
    GraphCompileFailure {
        message: message.into(),
        diagnostics,
    }
}
