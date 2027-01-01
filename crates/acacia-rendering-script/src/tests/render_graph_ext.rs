use acacia_gpu::RuntimeRenderTextureRegistry;
use acacia_render::RenderGraphError;
use acacia_render::engine::{RhiRenderGraph, wrap_rhi_graph};
use acacia_script_host::test_harness::ScriptHarness;

use crate::{RenderGraphScriptExt, RuntimeRenderTexture};

#[test]
fn render_graph_import_texture_imports_owned_render_texture_and_refuses_bad_names() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(RuntimeRenderTextureRegistry::new());
    let node = harness.spawn();

    harness.ctx(node, |ctx| {
        let rt = RuntimeRenderTexture::create_ldr(ctx, 16, 16).unwrap();
        let mut graph = wrap_rhi_graph(RhiRenderGraph::new(16, 16), None);

        let handle = graph.import_texture("owned_target", &rt).unwrap();
        assert!(handle.is_valid());
        assert_eq!(graph.texture("owned_target"), Some(handle));

        assert!(matches!(
            graph.import_texture("   ", &rt),
            Err(RenderGraphError::InvalidTargetName { .. })
        ));
        assert!(matches!(
            graph.import_texture("owned_target", &rt),
            Err(RenderGraphError::DuplicateResource(_))
        ));
    });
}
