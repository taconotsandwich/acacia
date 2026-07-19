pub mod error;
pub mod graph;
// Build-time adapter and private lowering IR. Both stay behind the explicit
// authoring feature so runtime/default users do not depend on graph sources.
#[cfg(feature = "graph-authoring")]
mod graph_authoring;
#[cfg(feature = "graph-authoring")]
#[allow(dead_code)]
mod graph_compiler;
pub mod preprocessor;
pub mod registry;
pub mod source_map;
pub mod source_provider;
pub mod variant_cache;

pub use error::ShaderError;
pub use graph::{NodeId, ShaderGraph, ShaderGraphError, ShaderNode};
#[cfg(feature = "graph-authoring")]
pub use graph_authoring::{
    shader_graph_domain, ShaderGraphCompiler, ShaderGraphDescriptorKeys,
    SHADER_GRAPH_COMPILER_VERSION, SHADER_GRAPH_DOMAIN_KEY, SHADER_GRAPH_DOMAIN_VERSION,
};
pub use preprocessor::{preprocess, PreprocessOutput};
pub use registry::{
    content_key, validate_composed_wgsl, validate_variant_set, ComposedVariant, ShaderVariantSet,
    VariantValidationError,
};
pub use source_map::{SourceMap, SourceMapping};
pub use source_provider::{InMemorySourceProvider, ShaderSourceProvider};
pub use variant_cache::{ShaderVariantCache, VariantKey};

use std::sync::Arc;

use acacia_app::{App, Plugin};
use acacia_core::{Asset, Resource as CoreResource};
use acacia_ecs::{Phase, Res, ResMut};
use acacia_loader::server::AssetServer;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Shader
// ---------------------------------------------------------------------------

/// CPU-side shader source. GPU compilation is deferred to the render graph phase.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Shader {
    pub name: String,
    pub source: String,
    pub entry_points: Vec<String>,
}

impl CoreResource for Shader {}
impl Asset for Shader {}

// ---------------------------------------------------------------------------
// ShaderLoader
// ---------------------------------------------------------------------------

/// Loads a `Shader` from a WGSL source file. The file must be valid UTF-8.
/// Entry points are extracted by scanning for `@vertex` and `@fragment`
/// function declarations.
pub struct ShaderLoader;

impl AssetLoader for ShaderLoader {
    type Asset = Shader;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Shader, AssetError> {
        let source = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(format!("shader not valid UTF-8: {e}")))?;

        let entry_points = extract_entry_points(&source);

        // Use the first line comment as name, or "unnamed"
        let name = source
            .lines()
            .find(|line| line.starts_with("//"))
            .map(|line| line.trim_start_matches("//").trim().to_string())
            .unwrap_or_else(|| "unnamed".to_string());

        Ok(Shader {
            name,
            source,
            entry_points,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["wgsl"]
    }
}

/// Extract entry point function names by scanning for `fn <name>` associated with
/// `@vertex`, `@fragment`, or `@compute` annotations. Handles annotations on
/// the same line as `fn` or on a preceding line.
fn extract_entry_points(source: &str) -> Vec<String> {
    let mut entry_points = Vec::new();
    let mut prev_was_entry_annotation = false;

    for line in source.lines() {
        let code_part = match line.find("//") {
            Some(idx) => &line[..idx],
            None => line,
        };
        let trimmed = code_part.trim();
        let has_annotation = trimmed.contains("@vertex")
            || trimmed.contains("@fragment")
            || trimmed.contains("@compute");

        if has_annotation {
            prev_was_entry_annotation = true;
        }

        // Check for fn on this line (handles both same-line and next-line cases)
        if prev_was_entry_annotation {
            let fn_name = extract_fn_name(trimmed);
            if let Some(name) = fn_name {
                entry_points.push(name);
                prev_was_entry_annotation = false;
            }
        }
    }

    entry_points
}

/// Extract a function name from a line containing `fn <name>(`.
/// Searches for the `fn ` token anywhere in the line to handle
/// lines like `@vertex fn vs_main(...)`.
fn extract_fn_name(trimmed: &str) -> Option<String> {
    let fn_idx = trimmed.find("fn ")?;
    // Verify that 'fn' is at a word boundary (start of line or preceded by space)
    if fn_idx > 0 {
        let prev_char = trimmed.as_bytes()[fn_idx - 1];
        if prev_char != b' ' && prev_char != b'\t' {
            return None;
        }
    }
    let after_fn = &trimmed[fn_idx + 3..];
    let name = after_fn.split('(').next()?.trim();
    if name.is_empty() {
        return None;
    }
    Some(name.to_string())
}

// ---------------------------------------------------------------------------
// Hot-reload system
// ---------------------------------------------------------------------------

/// System that listens for asset reload events and queues shader variant
/// cache invalidations. The actual invalidation (which requires GPU access
/// via `ShaderModuleStore`) is deferred to the render graph phase, which
/// calls `drain_pending_invalidations()` on the cache.
fn shader_hot_reload_system(server: Res<AssetServer>, mut cache: ResMut<ShaderVariantCache>) {
    use acacia_loader::server::AssetEvent;

    for event in server.drain_events() {
        if let AssetEvent::Reloaded { id } = event {
            if let Some(path) = server.id_to_path(id) {
                cache.queue_invalidation(path);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// ShaderPlugin
// ---------------------------------------------------------------------------

pub struct ShaderPlugin {
    provider: Arc<dyn ShaderSourceProvider>,
}

impl ShaderPlugin {
    pub fn new(provider: Arc<dyn ShaderSourceProvider>) -> Self {
        Self { provider }
    }
}

impl Plugin for ShaderPlugin {
    fn build(&self, app: &mut App) {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(ShaderLoader);
        app.add_resource(ShaderVariantCache::new(Arc::clone(&self.provider)));
        app.add_system(Phase::EarlyUpdate, shader_hot_reload_system);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    const SAMPLE_WGSL: &str = r#"// Basic shader
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}
"#;

    #[test]
    fn shader_loader_parses_wgsl() {
        let loader = ShaderLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let shader = loader
            .load(SAMPLE_WGSL.as_bytes(), &mut ctx)
            .expect("should parse");
        assert_eq!(shader.name, "Basic shader");
        assert!(shader.source.contains("@vertex"));
        assert_eq!(shader.entry_points, vec!["vs_main", "fs_main"]);
    }

    #[test]
    fn shader_loader_rejects_non_utf8() {
        let loader = ShaderLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let result = loader.load(&[0xFF, 0xFE, 0x00], &mut ctx);
        assert!(result.is_err());
    }

    #[test]
    fn shader_loader_empty_source() {
        let loader = ShaderLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let shader = loader.load(b"", &mut ctx).expect("should parse empty");
        assert_eq!(shader.name, "unnamed");
        assert!(shader.entry_points.is_empty());
    }

    #[test]
    fn shader_loader_extensions() {
        let loader = ShaderLoader;
        assert_eq!(loader.extensions(), &["wgsl"]);
    }

    #[test]
    fn integration_load_through_server() {
        let mut server = AssetServer::new();
        server.register_loader(ShaderLoader);

        let id = AssetId::new();
        let handle = server.load_from_bytes::<Shader>(id, SAMPLE_WGSL.as_bytes());

        assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);
        let shader = handle.get().unwrap();
        assert_eq!(shader.entry_points.len(), 2);
    }

    #[test]
    fn extract_entry_points_finds_compute() {
        let source = r#"@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    // compute work
}
"#;
        let entries = extract_entry_points(source);
        assert_eq!(entries, vec!["cs_main"]);
    }

    #[test]
    fn extract_entry_points_finds_all_stages() {
        let source = r#"@vertex
fn vs_main() -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0, 0.0, 0.0, 1.0);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {}
"#;
        let entries = extract_entry_points(source);
        assert_eq!(entries, vec!["vs_main", "fs_main", "cs_main"]);
    }

    #[test]
    fn extract_entry_points_same_line_annotation() {
        let source = "@vertex fn vs_main() -> @builtin(position) vec4<f32> {\n    return vec4<f32>(0.0, 0.0, 0.0, 1.0);\n}\n";
        let entries = extract_entry_points(source);
        assert_eq!(entries, vec!["vs_main"]);
    }

    #[test]
    fn plugin_registers_loader_and_variant_cache() {
        let provider = Arc::new(InMemorySourceProvider::new());
        let plugin = ShaderPlugin::new(provider);
        let mut app = App::new();
        app.add_resource(AssetServer::new());
        plugin.build(&mut app);
        let _ = app.world.resource::<ShaderVariantCache>();
    }
}
