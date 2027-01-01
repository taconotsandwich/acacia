//! The adapter that publishes a compiled Shader Graph as the assets a
//! project loads. It lives here, above acacia-shader, because what a graph
//! publishes is a material.

use crate::ShaderSubgraph;
use acacia_core::{Asset, AssetId, AssetRef, FilterMode, TextureWrapMode};
use acacia_graph::{
    DescriptorRef, GraphAuxiliaryOutput, GraphCompileContext, GraphCompileError, GraphCompileOutput, GraphCompiler,
    GraphDiagnostic, GraphDiagnostics, GraphDocument,
};
use acacia_shader::{
    SHADER_GRAPH_COMPILER_VERSION, Shader, ShaderGraphMaster, ShaderGraphReflection, ShaderGraphValue,
    compile_shader_graph, compile_shader_subgraph, shader_graph_domain, shader_graph_is_subgraph,
};
use acacia_value::Value;
use serde::Serialize;

use acacia_render::material::{
    MATERIAL_SHADER_SCHEMA, MaterialPbrLobes, MaterialPropertyDescriptor, MaterialPropertyKind,
    MaterialSamplerDescriptor, MaterialShader, MaterialShaderDescriptor, MaterialShaderRenderDescriptor,
    TextureSampler,
};

/// The subasset a compiled graph publishes its material shader as.
const SHADER_GRAPH_MATERIAL_SHADER_OUTPUT: &str = "material.acaciadata";

/// The default sampler for a graph texture: repeating in both axes and
/// filtered linearly at every level.
const GRAPH_TEXTURE_SAMPLER: TextureSampler = TextureSampler {
    wrap_u: TextureWrapMode::Repeat,
    wrap_v: TextureWrapMode::Repeat,
    mag: FilterMode::Linear,
    min: FilterMode::Linear,
    mip: FilterMode::Linear,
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

    /// Publishes the graph's surface provider as the source's shader and,
    /// beside it, the material shader that draws it through its master's
    /// engine passes. A Shader Subgraph publishes its interface instead.
    fn compile(
        &self,
        graph: &GraphDocument,
        context: &mut GraphCompileContext<'_>,
    ) -> Result<GraphCompileOutput, GraphCompileError> {
        if shader_graph_is_subgraph(graph) {
            let interface = ShaderSubgraph::from(compile_shader_subgraph(graph, context)?);
            return Ok(GraphCompileOutput::new(ShaderSubgraph::TYPE_NAME, encode(&interface)?));
        }
        let Some(source) = context.source_asset() else {
            return Err(material_failure(
                "a Shader Graph needs the asset it compiles into to publish its material",
            ));
        };
        let compiled = compile_shader_graph(graph, context)?;
        let material_bytes = encode(&material_shader_descriptor(source, &compiled.reflection))?;
        let mut output = GraphCompileOutput::new(Shader::TYPE_NAME, compiled.wgsl.into_bytes());
        output.auxiliary_outputs.push(GraphAuxiliaryOutput {
            name: SHADER_GRAPH_MATERIAL_SHADER_OUTPUT.to_owned(),
            type_name: MaterialShader::TYPE_NAME.to_owned(),
            bytes: material_bytes,
        });
        output.debug_symbols = compiled.debug_symbols;
        Ok(output)
    }
}

/// The material shader drawing the provider published at `source` through
/// the engine passes of its master.
fn material_shader_descriptor(source: AssetId, reflection: &ShaderGraphReflection) -> MaterialShaderDescriptor {
    let uniforms = reflection.uniforms.iter().map(|uniform| {
        let (kind, value) = match uniform.default {
            ShaderGraphValue::Float(value) => (MaterialPropertyKind::Float, Value::from_f32(value)),
            ShaderGraphValue::Vec2(value) => (MaterialPropertyKind::Vec2, Value::Vec2(value.into())),
            ShaderGraphValue::Vec3(value) => (MaterialPropertyKind::Vec3, Value::Vec3(value.into())),
            ShaderGraphValue::Vec4(value) => (MaterialPropertyKind::Vec4, Value::Vec4(value.into())),
            ShaderGraphValue::Color([r, g, b, a]) => (
                MaterialPropertyKind::Color,
                Value::Color(acacia_core::engine::color(r, g, b, a)),
            ),
            ShaderGraphValue::Int(value) => (MaterialPropertyKind::Int, Value::Int(i64::from(value))),
            ShaderGraphValue::UInt(value) => (MaterialPropertyKind::UInt, Value::Int(i64::from(value))),
            ShaderGraphValue::Bool(value) => (MaterialPropertyKind::Bool, Value::Bool(value)),
        };
        MaterialPropertyDescriptor {
            name: uniform.name.clone(),
            shader_name: Some(uniform.shader_name.clone()),
            kind,
            default: Some(value),
            sampler: None,
            color_space: None,
        }
    });
    let textures = reflection.textures.iter().map(|texture| MaterialPropertyDescriptor {
        name: texture.name.clone(),
        shader_name: Some(texture.shader_name.clone()),
        kind: MaterialPropertyKind::Texture,
        default: Some(Value::Asset(texture.default_asset.unwrap_or_default())),
        sampler: Some(texture.sampler.clone()),
        color_space: Some(texture.color_space),
    });
    MaterialShaderDescriptor {
        schema: MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::new(source),
        properties: uniforms.chain(textures).collect(),
        samplers: reflection
            .textures
            .iter()
            .map(|texture| MaterialSamplerDescriptor {
                name: texture.sampler.clone(),
                state: TextureSampler {
                    wrap_u: texture.wrap_mode,
                    wrap_v: texture.wrap_mode,
                    ..GRAPH_TEXTURE_SAMPLER
                },
            })
            .collect(),
        render: match reflection.master {
            ShaderGraphMaster::Unlit => MaterialShaderRenderDescriptor::Unlit,
            ShaderGraphMaster::Pbr { lobes } => MaterialShaderRenderDescriptor::Pbr {
                lobes: MaterialPbrLobes {
                    clearcoat: lobes.clearcoat,
                    sheen: lobes.sheen,
                    specular: lobes.specular,
                    anisotropy: lobes.anisotropy,
                    transmission: lobes.transmission,
                },
            },
        },
    }
}

/// `value` as the acaciadata an output's bytes hold.
fn encode(value: &impl Serialize) -> Result<Vec<u8>, GraphCompileError> {
    acacia_binary::to_value(value)
        .map_err(|error| error.to_string())
        .and_then(|value| acacia_binary::binary_value::encode(&value).map_err(|error| error.to_string()))
        .map_err(material_failure)
}

fn material_failure(reason: impl Into<String>) -> GraphCompileError {
    let mut diagnostics = GraphDiagnostics::new();
    diagnostics.push(GraphDiagnostic::error("shader.material", reason));
    GraphCompileError {
        message: "Shader Graph material publishing failed".to_owned(),
        diagnostics,
    }
}

#[cfg(test)]
#[path = "tests/shader_graph_compiler.rs"]
mod tests;
