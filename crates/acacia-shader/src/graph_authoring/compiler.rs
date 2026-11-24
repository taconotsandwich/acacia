use std::collections::{BTreeMap, BTreeSet};

use acacia_core::VariableScope;
use acacia_graph::{
    GraphCompileContext, GraphCompileError, GraphDiagnostic, GraphDocument, GraphElementId, validate_core,
};

use crate::ShaderGraphReflection;
use crate::graph_compiler::compile_graph;

use super::lowering::errors::{compile_failure, warning_element};
use super::lowering::lower;
use super::{SHADER_GRAPH_DOMAIN_KEY, SHADER_GRAPH_DOMAIN_VERSION, failure, shader_graph_domain};

/// A Shader Graph compiled to WGSL, before anything publishes it as assets.
#[derive(Debug, Clone)]
pub struct CompiledShaderGraph {
    /// The surface provider its master's surface contract composes: the
    /// material's bindings and surface functions, importing nothing.
    pub wgsl: String,
    pub reflection: ShaderGraphReflection,
    /// The WGSL name each authored element compiled to.
    pub debug_symbols: BTreeMap<GraphElementId, String>,
}

/// Compile an authored Shader Graph document to its WGSL surface provider and
/// its reflection.
///
/// Diagnostics that do not fail the compile go to `context`. This is
/// build/editor-facing only: runtime builds load what a publishing adapter
/// made of the result and never see the GraphDocument.
pub fn compile_shader_graph(
    graph: &GraphDocument,
    context: &mut GraphCompileContext<'_>,
) -> Result<CompiledShaderGraph, GraphCompileError> {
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
    let compiled = compile_graph(&lowered.ir, &BTreeSet::new()).map_err(|error| compile_failure(error, &lowered))?;
    let reflection = compiled.reflection();

    for warning in &compiled.warnings {
        let mut diagnostic = GraphDiagnostic::warning("shader.compile_warning", warning);
        if let Some(element) = warning_element(warning, &lowered) {
            diagnostic = diagnostic.with_element(element);
        }
        context.push_diagnostic(diagnostic);
    }

    // A parameter compiles to the WGSL names the layout gave its property.
    let mut debug_symbols = lowered.debug_symbols;
    for variable in &graph.variables {
        if variable.scope != VariableScope::Input {
            continue;
        }
        let symbol = if let Some(field) = compiled.layout.uniform_field(&variable.name) {
            format!("material.{}", field.wgsl_name)
        } else if let Some(slot) = compiled.layout.texture(&variable.name) {
            format!("{}_texture", slot.wgsl_name)
        } else {
            continue;
        };
        debug_symbols.insert(GraphElementId::Variable(variable.id), symbol);
    }

    Ok(CompiledShaderGraph {
        wgsl: compiled.wgsl,
        reflection,
        debug_symbols,
    })
}
