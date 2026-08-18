mod asset;
pub mod error;
#[cfg(feature = "graph-authoring")]
pub mod graph;
mod library_codec;
// Build-time adapter and private lowering IR. Both stay behind the explicit
// authoring feature so runtime/default users do not depend on graph sources.
#[cfg(feature = "graph-authoring")]
mod graph_authoring;
#[cfg(feature = "graph-authoring")]
#[allow(dead_code)]
mod graph_compiler;
#[cfg(feature = "authoring")]
pub mod preprocessor;
#[cfg(feature = "authoring")]
pub mod registry;
#[cfg(feature = "authoring")]
pub mod source_map;
#[cfg(feature = "authoring")]
pub mod source_provider;
pub mod variant_cache;

#[cfg(feature = "compute")]
pub use asset::ComputeShaderMetadata;
pub use asset::{ShaderAsset, ShaderAssetCodecError, ShaderAssetLoader};
pub use error::ShaderError;
#[cfg(feature = "graph-authoring")]
pub use graph::{NodeId, ShaderGraph, ShaderGraphError, ShaderNode};
#[cfg(feature = "graph-authoring")]
pub use graph_authoring::{
    shader_graph_domain, ShaderGraphCompiler, ShaderGraphDescriptorKeys,
    SHADER_GRAPH_COMPILER_VERSION, SHADER_GRAPH_DOMAIN_KEY, SHADER_GRAPH_DOMAIN_VERSION,
};
pub use library_codec::{ShaderLibraryCodecError, EMPTY_SHADER_LIBRARY};
#[cfg(feature = "authoring")]
pub use preprocessor::{preprocess, PreprocessOutput};
#[cfg(feature = "authoring")]
pub use registry::{
    compose_variant, content_key, validate_composed_wgsl, validate_variant_set, ComposedVariant,
    ShaderVariantSet, VariantValidationError,
};
#[cfg(feature = "authoring")]
pub use source_map::{SourceMap, SourceMapping};
#[cfg(feature = "authoring")]
pub use source_provider::{InMemorySourceProvider, ShaderSourceProvider};
pub use variant_cache::{ShaderLibrary, ShaderLibraryError, ShaderVariantCache, VariantKey};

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
            .register_loader(ShaderAssetLoader);
        app.add_resource(ShaderVariantCache::new(Arc::clone(&self.library)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_registers_baked_variant_cache() {
        let plugin = ShaderPlugin::new(Arc::new(ShaderLibrary::new()));
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        plugin.build(&mut app);
        let _ = app.world.resource::<ShaderVariantCache>();
    }
}
