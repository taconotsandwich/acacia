#![recursion_limit = "256"]
#![forbid(unsafe_code)]

mod asset;
mod byte_codec;
#[cfg(feature = "authoring")]
mod compute_inputs;
pub mod engine;
pub mod error;
mod library_codec;
mod lit_sprite;
#[cfg(feature = "authoring")]
mod material_inputs;
// Build-time graph compiler, its private lowering IR and what it reflects.
// All stay behind the explicit authoring feature so runtime/default users do
// not depend on graph sources.
#[cfg(feature = "graph-authoring")]
mod graph_authoring;
#[cfg(feature = "graph-authoring")]
#[allow(dead_code)]
mod graph_compiler;
#[cfg(feature = "graph-authoring")]
mod graph_reflection;
#[cfg(feature = "authoring")]
pub mod preprocessor;
#[cfg(feature = "authoring")]
pub mod registry;
#[cfg(feature = "authoring")]
mod reserved_names;
pub mod script;
#[cfg(feature = "authoring")]
pub mod source_map;
#[cfg(feature = "authoring")]
pub mod source_provider;
mod target_pipelines;
pub mod variant_cache;
#[cfg(feature = "authoring")]
mod wgsl_text;

/// The supported version of the baked shader asset header.
pub const SHADER_ASSET_VERSION: u32 = 0;

/// The uniform member that holds the alpha a surface is cut off at.
pub const MATERIAL_ALPHA_CUTOFF_FIELD: &str = "_acacia_alpha_cutoff";
/// The uniform member that says whether a surface is lit from both sides.
pub const MATERIAL_DOUBLE_SIDED_FIELD: &str = "_acacia_double_sided";

#[cfg(feature = "compute")]
pub use asset::ComputePackageError;
pub use asset::{Shader, ShaderCodecError, ShaderLoader};
#[cfg(feature = "authoring")]
pub use compute_inputs::{AuthoredComputeBinding, number_compute_inputs};
pub use error::ShaderError;
#[cfg(feature = "graph-authoring")]
pub use graph_authoring::{
    CompiledShaderGraph, SHADER_GRAPH_COMPILER_VERSION, SHADER_GRAPH_DOMAIN_KEY, SHADER_GRAPH_DOMAIN_VERSION,
    ShaderGraphDescriptorKeys, ShaderSubgraphInterface, ShaderSubgraphPort, ShaderSubgraphPortDefault,
    ShaderSubgraphValueType, compile_shader_graph, compile_shader_subgraph, shader_graph_domain,
    shader_graph_is_subgraph, shader_graph_node_is_polymorphic, shader_graph_node_kinds,
    shader_graph_port_is_polymorphic, shader_subgraph_interface,
};
#[cfg(feature = "graph-authoring")]
pub use graph_reflection::{
    ShaderGraphMaster, ShaderGraphPbrLobes, ShaderGraphReflection, ShaderGraphTexture, ShaderGraphUniform,
    ShaderGraphValue,
};
pub use library_codec::{EMPTY_SHADER_LIBRARY, ShaderLibraryCodecError};
pub use lit_sprite::LitSpriteCoverage;
#[cfg(feature = "authoring")]
pub use material_inputs::{
    AuthoredMaterialBinding, MaterialInputError, MaterialInputType, MaterialInputs, refuse_authored_material_bindings,
};
#[cfg(feature = "authoring")]
pub use preprocessor::{PreprocessOutput, preprocess};
#[cfg(feature = "authoring")]
pub use registry::{
    ComposedVariant, ShaderVariantSet, SurfaceShaderContract, VariantValidationError, WgslValidationError,
    compose_variant, content_key, validate_composed_wgsl, validate_variant_set,
};
#[cfg(feature = "authoring")]
pub use source_map::{SourceMap, SourceMapping};
#[cfg(feature = "authoring")]
pub use source_provider::{InMemorySourceProvider, ShaderSourceProvider};
pub use target_pipelines::{PipelineBatch, TargetPipelines};
pub use variant_cache::{ShaderLibrary, ShaderLibraryError, ShaderVariantCache, VariantKey};
#[cfg(feature = "authoring")]
pub use wgsl_text::without_comments;

use std::sync::Arc;

use acacia_app::{App, Plugin};

pub struct ShaderPlugin {
    library: Arc<ShaderLibrary>,
}

impl ShaderPlugin {
    pub fn new(library: Arc<ShaderLibrary>) -> Self {
        Self { library }
    }
}

impl Plugin for ShaderPlugin {
    fn build(&self, app: &mut App) {
        app.world
            .get_resource_mut::<acacia_loader::AssetServer>()
            .expect("ShaderPlugin requires AssetLoaderPlugin to be installed first")
            .register_loader(ShaderLoader);
        app.add_resource(ShaderVariantCache::new(Arc::clone(&self.library)));
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
