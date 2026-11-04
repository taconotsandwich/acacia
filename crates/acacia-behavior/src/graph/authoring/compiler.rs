use acacia_binary::binary_value;
use acacia_binary::value::{Table, Value};
use acacia_graph::{
    DescriptorRef, GraphCompileContext, GraphCompileFailure, GraphCompileOutput, GraphCompiler,
    GraphDiagnostic, GraphDiagnostics, GraphDocument, validate_core,
};
use base64::Engine;

use super::encode::encode_graph;
use super::keys::{
    BEHAVIOR_GRAPH_COMPILER_VERSION, BEHAVIOR_GRAPH_DOMAIN_KEY, BEHAVIOR_GRAPH_DOMAIN_VERSION,
    behavior_graph_domain,
};
use super::lower::lower;
use crate::BehaviorGraph;

/// The data type a compiled graph loads as, and its one payload field, as the
/// managed `BehaviorGraphAsset` names them.
const ASSET_TYPE_NAME: &str = "BehaviorGraphAsset";
const RUNTIME_BYTES_FIELD: &str = "runtime_bytes_base64";

/// Lowers an authored behavior graph to the asset `AgentBrain` loads.
///
/// The compiler holds no task definitions: a typed task's config takes its
/// kinds from the values the document holds, the editor checks them against
/// the weaver's manifest, and `AgentBrain.SetGraph` rejects what no longer
/// binds.
#[derive(Debug, Clone, Default)]
pub struct BehaviorGraphCompiler;

impl BehaviorGraphCompiler {
    pub fn new() -> Self {
        Self
    }
}

impl GraphCompiler for BehaviorGraphCompiler {
    fn domain(&self) -> DescriptorRef {
        behavior_graph_domain()
    }

    fn version(&self) -> &'static str {
        BEHAVIOR_GRAPH_COMPILER_VERSION
    }

    fn compile(
        &self,
        graph: &GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileFailure> {
        if graph.domain != behavior_graph_domain() {
            return Err(failure(GraphDiagnostic::error(
                "behavior.domain_mismatch",
                format!(
                    "expected domain '{BEHAVIOR_GRAPH_DOMAIN_KEY}', found '{}'",
                    graph.domain.key
                ),
            )));
        }
        if graph.domain_version != BEHAVIOR_GRAPH_DOMAIN_VERSION {
            return Err(failure(GraphDiagnostic::error(
                "behavior.domain_version",
                format!(
                    "Behavior Graph domain: unsupported version {}; expected {BEHAVIOR_GRAPH_DOMAIN_VERSION}",
                    graph.domain_version
                ),
            )));
        }
        let core_diagnostics = validate_core(graph);
        if core_diagnostics.has_errors() {
            return Err(GraphCompileFailure {
                message: "Behavior Graph failed core validation".to_string(),
                diagnostics: core_diagnostics,
            });
        }
        for diagnostic in core_diagnostics {
            context.push_diagnostic(diagnostic);
        }

        let mut diagnostics = GraphDiagnostics::new();
        let lowered = lower(graph, context, &mut diagnostics);
        let raw = match lowered {
            Some(raw) if !diagnostics.has_errors() => raw,
            _ => {
                return Err(GraphCompileFailure {
                    message: first_message(&diagnostics),
                    diagnostics,
                });
            }
        };
        let bytes = encode_graph(&raw);
        BehaviorGraph::from_runtime_bytes(&bytes).map_err(|error| {
            failure(GraphDiagnostic::error(
                "behavior.runtime_rejected",
                format!("the runtime rejects the compiled graph: {error}"),
            ))
        })?;

        let mut fields = Table::new();
        fields.insert(
            "type".to_string(),
            Value::String(ASSET_TYPE_NAME.to_string()),
        );
        fields.insert(
            RUNTIME_BYTES_FIELD.to_string(),
            Value::String(base64::engine::general_purpose::STANDARD.encode(bytes)),
        );
        let payload = binary_value::encode(&Value::Table(fields)).map_err(|error| {
            failure(GraphDiagnostic::error(
                "behavior.encode_failed",
                format!("the compiled graph asset does not encode: {error}"),
            ))
        })?;
        Ok(GraphCompileOutput::new(ASSET_TYPE_NAME, payload))
    }
}

fn first_message(diagnostics: &GraphDiagnostics) -> String {
    diagnostics.iter().next().map_or_else(
        || "Behavior Graph failed to compile".to_string(),
        |diagnostic| format!("Behavior Graph failed to compile: {}", diagnostic.message),
    )
}

fn failure(diagnostic: GraphDiagnostic) -> GraphCompileFailure {
    let mut diagnostics = GraphDiagnostics::new();
    let message = diagnostic.message.clone();
    diagnostics.push(diagnostic);
    GraphCompileFailure {
        message,
        diagnostics,
    }
}
