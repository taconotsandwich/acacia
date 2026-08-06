use std::collections::BTreeSet;

use acacia_core::Asset;
use acacia_graph::{
    GraphAuxiliaryOutput, GraphCompileContext, GraphCompileError, GraphCompileOutput, GraphCompiler, GraphDiagnostic,
    GraphDocument, validate_core,
};

use crate::graph_compiler::compile_graph;
use crate::{Shader, ShaderGraphReflection};

use super::lowering::{compile_failure, lower, warning_element};
use super::{
    SHADER_GRAPH_COMPILER_VERSION, SHADER_GRAPH_DOMAIN_KEY, SHADER_GRAPH_DOMAIN_VERSION, failure, shader_graph_domain,
};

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
    fn domain(&self) -> acacia_graph::DescriptorRef {
        shader_graph_domain()
    }

    fn version(&self) -> &'static str {
        SHADER_GRAPH_COMPILER_VERSION
    }

    fn compile(
        &self,
        graph: &GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileError> {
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
                        "Shader Graph domain: unsupported version {}; expected {}",
                        graph.domain_version, SHADER_GRAPH_DOMAIN_VERSION
                    ),
                )],
            ));
        }

        let core_diagnostics = validate_core(graph);
        if core_diagnostics.has_errors() {
            return Err(GraphCompileError {
                message: "Shader Graph failed core validation".to_string(),
                diagnostics: core_diagnostics,
            });
        }
        for diagnostic in core_diagnostics {
            context.push_diagnostic(diagnostic);
        }

        let lowered = lower(graph, context)?;
        let compiled =
            compile_graph(&lowered.ir, &BTreeSet::new()).map_err(|error| compile_failure(error, &lowered))?;
        let reflection = compiled.reflection();

        for warning in compiled.warnings {
            let mut diagnostic = GraphDiagnostic::warning("shader.compile_warning", &warning);
            if let Some(element) = warning_element(&warning, &lowered) {
                diagnostic = diagnostic.with_element(element);
            }
            context.push_diagnostic(diagnostic);
        }

        let reflection_bytes = reflection.encode().map_err(|error| {
            failure(
                "Shader Graph reflection encoding failed",
                [GraphDiagnostic::error("shader.reflection", error.to_string())],
            )
        })?;
        let mut output = GraphCompileOutput::new(Shader::TYPE_NAME, compiled.wgsl.into_bytes());
        output.auxiliary_outputs.push(GraphAuxiliaryOutput {
            name: "reflection.shader-reflection".to_owned(),
            type_name: ShaderGraphReflection::TYPE_NAME.to_owned(),
            bytes: reflection_bytes,
        });
        output.debug_symbols = lowered.debug_symbols;
        Ok(output)
    }
}
