use super::*;

#[test]
fn camera_uniforms_size_is_304() {
    assert_eq!(
        std::mem::size_of::<CameraUniforms>(),
        304,
        "CameraUniforms must be exactly 304 bytes to match WGSL std140 layout"
    );
}

#[test]
fn camera_uniforms_alignment_multiple_of_16() {
    assert_eq!(
        std::mem::size_of::<CameraUniforms>() % 16,
        0,
        "CameraUniforms size must be a multiple of 16 for std140 alignment"
    );
}

#[test]
fn material_store_insert_and_get_typed() {
    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(
        id,
        UnlitMaterial {
            base_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );

    let got = store.get::<UnlitMaterial>(id);
    assert!(got.is_some(), "should retrieve an inserted UnlitMaterial");
    assert_eq!(got.unwrap().base_color, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn material_store_get_wrong_type_returns_none() {
    // Define a second material type to test type safety.
    use std::any::Any;
    struct DummyMaterial;
    impl acacia_material::material::Material for DummyMaterial {
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
        fn pipeline_kind(&self) -> acacia_material::MaterialPipelineKind {
            acacia_material::MaterialPipelineKind::Unlit
        }
        fn alpha_mode(&self) -> AlphaMode {
            AlphaMode::Opaque
        }
    }

    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(
        id,
        UnlitMaterial {
            base_color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
    );

    assert!(
        store.get::<DummyMaterial>(id).is_none(),
        "getting a material as the wrong type must return None"
    );
}

#[test]
fn frustum_culling_sphere_inside() {
    let proj = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 0.0, 5.0),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let frustum = Frustum::from_view_proj(proj * view);

    assert!(
        frustum.contains_sphere(glam::Vec3::ZERO, 1.0),
        "a sphere at the origin should be inside a frustum looking at the origin from z=5"
    );
}

#[test]
fn frustum_culling_sphere_outside() {
    let proj = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 0.0, 5.0),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let frustum = Frustum::from_view_proj(proj * view);

    assert!(
        !frustum.contains_sphere(glam::Vec3::new(200.0, 0.0, 0.0), 1.0),
        "a sphere 200 units to the right should be outside the frustum"
    );
}

#[test]
fn visibility_bitset_set_test_clear() {
    let mut bits = VisibilityBitset::new();
    bits.resize(128);

    bits.set(63, true);
    bits.set(64, true);

    assert!(
        bits.test(63),
        "bit 63 (last bit of first word) should be set"
    );
    assert!(
        bits.test(64),
        "bit 64 (first bit of second word) should be set"
    );
    assert!(!bits.test(65), "bit 65 should not be set");

    // Clear all bits, then verify 63 is no longer set.
    bits.clear();
    assert!(!bits.test(63), "bit 63 should be cleared after clear()");
    assert!(!bits.test(64), "bit 64 should be cleared after clear()");
}

#[test]
fn visibility_bitset_individual_clear() {
    let mut bits = VisibilityBitset::new();
    bits.resize(128);

    bits.set(63, true);
    bits.set(64, true);
    assert!(bits.test(63));

    // Clear only bit 63 by setting it to false.
    bits.set(63, false);
    assert!(!bits.test(63), "bit 63 should be cleared individually");
    assert!(bits.test(64), "bit 64 should still be set");
}

#[test]
fn draw_lists_empty() {
    let lists = DrawLists::new();
    assert!(lists.unlit.is_empty(), "unlit draw list should start empty");
    assert!(lists.lit.is_empty(), "lit draw list should start empty");
    assert!(
        lists.gbuffer.is_empty(),
        "gbuffer draw list should start empty"
    );
    assert!(
        lists.transparent.is_empty(),
        "transparent draw list should start empty"
    );
}

// ---------------------------------------------------------------------------
// Phase 7d: Unlit rendering
// ---------------------------------------------------------------------------

#[test]
fn render_pipeline_validates_with_unlit_features() {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_material::GBufferFeature));
    pipeline.add_feature(Box::new(acacia_material::DeferredLightingFeature));
    pipeline.add_feature(Box::new(OpaqueUnlitFeature));
    pipeline.add_feature(Box::new(TransparentFeature));
    pipeline.add_feature(Box::new(TonemapFeature::new()));
    pipeline.add_feature(Box::new(CompositeFeature));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn frame_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec!["unlit_forward", "transparent", "tonemap", "composite"],
        "compiled pass order must match the feature build order"
    );
}

#[test]
fn forward_plus_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_material::ForwardPlusLightingFeature::new().build(&mut graph, &world);
    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("forward-plus graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec![
            "forward_plus_lighting",
            "unlit_forward",
            "transparent",
            "tonemap",
            "composite",
        ]
    );
}

#[test]
fn deferred_decal_post_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_material::GBufferFeature.build(&mut graph, &world);
    acacia_post::DepthCopyFeature.build(&mut graph, &world);
    acacia_material::DecalFeature.build(&mut graph, &world);
    acacia_post::SsaoFeature::new().build(&mut graph, &world);
    acacia_material::DeferredLightingFeature.build(&mut graph, &world);
    OpaqueUnlitFeature.build(&mut graph, &world);
    acacia_material::SkyboxFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    acacia_post::BloomFeature::new().build(&mut graph, &world);
    acacia_post::ColorGradingFeature::new().build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    acacia_post::AntiAliasingFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("deferred graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec![
            "gbuffer",
            "depth_copy",
            "decals",
            "ssao",
            "ssao_blur",
            "deferred_lighting",
            "unlit_forward",
            "skybox",
            "transparent",
            "bloom_prefilter",
            "bloom_blur",
            "bloom_combine",
            "color_grading",
            "tonemap",
            "anti_aliasing",
            "composite",
        ]
    );
}

#[test]
fn no_camera_empty_world_no_crash() {
    // An empty world has no Camera3D component. Building the graph and compiling
    // must not panic.
    let mut graph = RenderGraph::new(64, 64);
    let world = World::new();

    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("should compile with empty world (no camera)");
    assert_eq!(compiled.pass_order.len(), 4);
}

// ---------------------------------------------------------------------------
// GPU integration: full 3-pass unlit pipeline (Phases 2+3)
// ---------------------------------------------------------------------------
