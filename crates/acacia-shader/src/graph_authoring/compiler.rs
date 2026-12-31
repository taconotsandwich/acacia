use std::collections::{BTreeMap, BTreeSet};

use acacia_core::VariableScope;
use acacia_graph::{
    GraphCompileContext, GraphCompileError, GraphDiagnostic, GraphDocument, GraphElementId, validate_core,
};

use crate::ShaderGraphReflection;
use crate::graph_compiler::{CompiledGraph, compile_graph};

use super::lowering::errors::{compile_failure, warning_element};
use super::lowering::{LoweredGraph, lower};
use super::subgraphs::{
    Origins, ShaderSubgraphInterface, check_material_graph, flatten, load_subgraphs, read_interface,
    shader_graph_is_subgraph, standalone_graph,
};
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
/// The Shader Subgraphs it uses are read through `context` and inlined.
/// Diagnostics that do not fail the compile go to `context`. This is
/// build/editor-facing only: runtime builds load what a publishing adapter
/// made of the result and never see the GraphDocument.
pub fn compile_shader_graph(
    graph: &GraphDocument,
    context: &mut GraphCompileContext<'_>,
) -> Result<CompiledShaderGraph, GraphCompileError> {
    check_document(graph, context)?;
    check_material_graph(graph)?;
    let sources = load_subgraphs(graph, context);
    let flat = flatten(graph, &sources, context.source_asset()).map_err(|diagnostics| GraphCompileError {
        message: "Shader Graph uses Shader Subgraphs it cannot inline".to_owned(),
        diagnostics,
    })?;
    let (lowered, compiled) = compile_flat(&flat.graph, &flat.origins, context)?;
    let reflection = compiled.reflection();

    // A parameter compiles to the WGSL names the layout gave its property.
    let mut debug_symbols = lowered.debug_symbols;
    debug_symbols.retain(|element, _| !flat.origins.contains(element));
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

/// Check the Shader Subgraph `graph` and read its interface: the ports a
/// Subgraph node using it shows.
///
/// Its body compiles on its own as well, each input reading its default, so
/// its errors fail this compile rather than first showing on a graph using
/// it. The Shader Subgraphs it uses are read through `context`; diagnostics
/// that do not fail the compile go to `context`.
pub fn compile_shader_subgraph(
    graph: &GraphDocument,
    context: &mut GraphCompileContext<'_>,
) -> Result<ShaderSubgraphInterface, GraphCompileError> {
    check_document(graph, context)?;
    if !shader_graph_is_subgraph(graph) {
        return Err(failure(
            "graph is not a Shader Subgraph",
            [GraphDiagnostic::error(
                "shader.subgraph_output",
                "a Shader Subgraph needs a Subgraph Output node",
            )],
        ));
    }
    let interface = read_interface(graph).map_err(|diagnostics| GraphCompileError {
        message: "Shader Subgraph interface is invalid".to_owned(),
        diagnostics,
    })?;
    let (standalone, mut origins) = standalone_graph(graph, &interface);
    let sources = load_subgraphs(&standalone, context);
    let flat = flatten(&standalone, &sources, context.source_asset()).map_err(|diagnostics| GraphCompileError {
        message: "Shader Subgraph uses Shader Subgraphs it cannot inline".to_owned(),
        diagnostics,
    })?;
    origins.extend(flat.origins);
    compile_flat(&flat.graph, &origins, context)?;
    Ok(interface.public())
}

/// Checks what every Shader Graph document must be, passing what does not
/// fail it on to `context`.
fn check_document(graph: &GraphDocument, context: &mut GraphCompileContext<'_>) -> Result<(), GraphCompileError> {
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
    Ok(())
}

/// Lowers and compiles a graph with its subgraphs inlined, saying what it
/// says about inlined elements on the Subgraph node they came from.
fn compile_flat(
    graph: &GraphDocument,
    origins: &Origins,
    context: &mut GraphCompileContext<'_>,
) -> Result<(LoweredGraph, CompiledGraph), GraphCompileError> {
    let remap = |failure: GraphCompileError| GraphCompileError {
        message: failure.message,
        diagnostics: origins.remap_all(failure.diagnostics),
    };
    let lowered = lower(graph, context).map_err(remap)?;
    let compiled =
        compile_graph(&lowered.ir, &BTreeSet::new()).map_err(|error| remap(compile_failure(error, &lowered)))?;
    let warnings = compiled.warnings.iter().map(|warning| {
        let diagnostic = GraphDiagnostic::warning("shader.compile_warning", warning);
        match warning_element(warning, &lowered) {
            Some(element) => diagnostic.with_element(element),
            None => diagnostic,
        }
    });
    for diagnostic in origins.remap_all(warnings) {
        context.push_diagnostic(diagnostic);
    }
    Ok((lowered, compiled))
}
