use super::*;
use acacia_rhi::TextureFormat;

#[test]
fn output_sizing_uses_the_native_viewport_without_changing_render_sizing() {
    let mut graph = RhiRenderGraph::new(32, 16);
    graph.set_native_output_rect(40, 20, 64, 32);
    let textures = TextureStore::new();
    assert_eq!(
        resolve_size(&ResourceSizing::ViewportRelative(1.0), &graph, &textures, 0).unwrap(),
        (32, 16)
    );
    assert_eq!(
        resolve_size(&ResourceSizing::OutputRelative(1.0), &graph, &textures, 0).unwrap(),
        (64, 32)
    );
    assert_eq!(
        resolve_size(&ResourceSizing::OutputRelative(0.5), &graph, &textures, 0).unwrap(),
        (32, 16)
    );
    assert_eq!(
        resolve_size(&ResourceSizing::OutputRelative(0.001), &graph, &textures, 0).unwrap(),
        (1, 1)
    );
}

#[test]
fn matching_sizing_follows_scaled_virtual_chains() {
    let mut graph = RhiRenderGraph::new(32, 16);
    graph.add_pass("source", |builder| {
        builder.write_color_fixed("source", TextureFormat::Rgba8Unorm, 90, 70);
    });
    graph.add_pass("half", |builder| {
        builder.write_color_scaled_matching("half", TextureFormat::Rgba8Unorm, "source", 0.5);
    });
    graph.add_pass("full", |builder| {
        builder.write_color_matching("full", TextureFormat::Rgba8Unorm, "half");
    });
    let VirtualResourceDesc::Texture { sizing, .. } = graph.resources[2].desc else {
        panic!("texture")
    };
    assert_eq!(
        resolve_size(&sizing, &graph, &TextureStore::new(), graph.resources.len()).unwrap(),
        (45, 35)
    );
}

#[test]
fn matching_sizing_rejects_cycles_and_non_texture_sources() {
    let mut graph = RhiRenderGraph::new(8, 8);
    graph.add_pass("cycle", |builder| {
        builder.write_color("cycle", TextureFormat::Rgba8Unorm);
    });
    graph.resources[0].desc = VirtualResourceDesc::Texture {
        format: TextureFormat::Rgba8Unorm,
        sizing: ResourceSizing::Matching {
            resource: VirtualResourceId(0),
            scale: 1.0,
        },
        dimension: TextureDimension::D2,
        depth_or_array_layers: 1,
        mip_levels: 1,
        sample_count: None,
        default_clear_color: None,
    };
    let sizing = ResourceSizing::Matching {
        resource: VirtualResourceId(0),
        scale: 1.0,
    };
    assert!(matches!(
        resolve_size(&sizing, &graph, &TextureStore::new(), 1),
        Err(RenderGraphError::CyclicDependency)
    ));
    graph.resources[0].desc = VirtualResourceDesc::Buffer {
        usage: BufferUsages::STORAGE,
        size: 4,
    };
    assert!(
        matches!(resolve_size(&sizing, &graph, &TextureStore::new(), 1), Err(RenderGraphError::ResourceNotTexture(name)) if name == "cycle")
    );
}
