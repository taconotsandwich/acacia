use acacia_core::{Asset, AssetId};
use acacia_graph::{
    DescriptorRef, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext,
    GraphCompileFailure, GraphCompileOutput, GraphCompiler, GraphDiagnostic, GraphDocument,
    GraphElementId, GraphTargetProfile, validate_core,
};

use super::keys::{
    AUDIO_GRAPH_COMPILER_VERSION, AUDIO_GRAPH_DOMAIN_KEY, AUDIO_GRAPH_DOMAIN_VERSION,
    audio_graph_domain,
};
use super::lower::{SourceNodes, lower};
use crate::source_graph::SourceGraphDefinition;
use acacia_audio_core::GraphError;

/// Compiles a shared-graph document of the Audio Graph domain into the runtime
/// `SourceGraphDefinition`. Everything about signals, channels, feedback and
/// memory limits stays the definition's own validation.
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioGraphCompiler;

impl AudioGraphCompiler {
    pub const fn new() -> Self {
        Self
    }

    /// Compile `graph` taking every asset reference as it stands, for a caller
    /// that looks the assets up itself, or not at all.
    pub fn compile_any_asset(
        &self,
        graph: &GraphDocument,
    ) -> Result<GraphCompileOutput, GraphCompileFailure> {
        let target = GraphTargetProfile::default();
        let mut resolver = AnyAsset;
        let mut context = GraphCompileContext::new(&target, &mut resolver);
        self.compile(graph, &mut context)
    }
}
test_access! {

/// Takes every reference as it stands.
pub(super) struct AnyAsset;
}

impl GraphAssetResolver for AnyAsset {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

impl GraphCompiler for AudioGraphCompiler {
    fn domain(&self) -> DescriptorRef {
        audio_graph_domain()
    }

    fn version(&self) -> &'static str {
        AUDIO_GRAPH_COMPILER_VERSION
    }

    fn compile(
        &self,
        graph: &GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileFailure> {
        if graph.domain != audio_graph_domain() {
            return Err(failure(
                "graph is not an Audio Graph",
                GraphDiagnostic::error(
                    "audio.domain_mismatch",
                    format!(
                        "expected domain '{AUDIO_GRAPH_DOMAIN_KEY}', found '{}'",
                        graph.domain.key
                    ),
                ),
            ));
        }
        if graph.domain_version != AUDIO_GRAPH_DOMAIN_VERSION {
            return Err(failure(
                "unsupported Audio Graph domain version",
                GraphDiagnostic::error(
                    "audio.domain_version",
                    format!(
                        "expected Audio Graph domain version {AUDIO_GRAPH_DOMAIN_VERSION}, found {}",
                        graph.domain_version
                    ),
                ),
            ));
        }

        let core_diagnostics = validate_core(graph);
        if core_diagnostics.has_errors() {
            return Err(GraphCompileFailure {
                message: "Audio Graph failed core validation".to_string(),
                diagnostics: core_diagnostics,
            });
        }
        for diagnostic in core_diagnostics {
            context.push_diagnostic(diagnostic);
        }

        let lowered = lower(graph, context).map_err(|diagnostics| GraphCompileFailure {
            message: "Audio Graph is not a valid source graph".to_string(),
            diagnostics,
        })?;
        let bytes = lowered.definition.to_runtime_bytes().map_err(|error| {
            failure(
                "Audio Graph is not a valid source graph",
                diagnostic(error, &lowered.source_nodes),
            )
        })?;

        let mut dependencies = context.dependencies().collect::<Vec<_>>();
        dependencies.sort_by_key(acacia_core::AssetId::uuid);
        let mut output = GraphCompileOutput::new(SourceGraphDefinition::TYPE_NAME, bytes);
        output.dependencies = dependencies;
        Ok(output)
    }
}
test_access! {

/// `error` on the authored node it came from.
pub(super) fn diagnostic(error: GraphError, source_nodes: &SourceNodes) -> GraphDiagnostic {
    let source = error.node.and_then(|node| source_nodes.get(&node).copied());
    let diagnostic = GraphDiagnostic::error("audio.source_graph", error.to_string());
    match source {
        Some(node) => diagnostic.with_element(GraphElementId::Node(node)),
        None => diagnostic,
    }
}
}

fn failure(message: &str, diagnostic: GraphDiagnostic) -> GraphCompileFailure {
    let mut failure = GraphCompileFailure::new(message);
    failure.diagnostics.push(diagnostic);
    failure
}
