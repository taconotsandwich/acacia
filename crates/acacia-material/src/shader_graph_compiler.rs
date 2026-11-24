//! The adapter that publishes a compiled Shader Graph as the assets a
//! project loads. It lives here, above acacia-shader, because what a graph
//! publishes is a material.

use acacia_core::Asset;
use acacia_graph::{
    DescriptorRef, GraphAuxiliaryOutput, GraphCompileContext, GraphCompileError, GraphCompileOutput, GraphCompiler,
    GraphDiagnostic, GraphDiagnostics, GraphDocument,
};
use acacia_shader::{
    SHADER_GRAPH_COMPILER_VERSION, Shader, ShaderGraphReflection, compile_shader_graph, shader_graph_domain,
};

/// The import worker's compiler for Shader Graph sources.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShaderGraphCompiler;

impl ShaderGraphCompiler {
    pub const fn new() -> Self {
        Self
    }
}

impl GraphCompiler for ShaderGraphCompiler {
    fn domain(&self) -> DescriptorRef {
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
        let compiled = compile_shader_graph(graph, context)?;
        let reflection_bytes = compiled.reflection.encode().map_err(|error| {
            let mut diagnostics = GraphDiagnostics::new();
            diagnostics.push(GraphDiagnostic::error("shader.reflection", error.to_string()));
            GraphCompileError {
                message: "Shader Graph reflection encoding failed".to_owned(),
                diagnostics,
            }
        })?;
        let mut output = GraphCompileOutput::new(Shader::TYPE_NAME, compiled.wgsl.into_bytes());
        output.auxiliary_outputs.push(GraphAuxiliaryOutput {
            name: "reflection.shader-reflection".to_owned(),
            type_name: ShaderGraphReflection::TYPE_NAME.to_owned(),
            bytes: reflection_bytes,
        });
        output.debug_symbols = compiled.debug_symbols;
        Ok(output)
    }
}

#[cfg(test)]
#[path = "tests/shader_graph_compiler.rs"]
mod tests;
