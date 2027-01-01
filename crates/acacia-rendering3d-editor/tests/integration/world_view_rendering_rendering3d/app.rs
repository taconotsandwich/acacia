use acacia_gpu::GpuDevice;
use acacia_node::NodeComponentRegistry;
use acacia_render::AcaciaRenderer;
use acacia_rendering_editor::viewport_world::app::{build_editor_viewport_app, build_editor_viewport_app_with_gpu};

#[test]
fn game_view_applies_authored_bloom_before_tonemap_preserving_editor_routing() {
    crate::initialize_editor_registry();
    use acacia_render::config::{AcaciaRenderFeatureConfig, AcaciaRendererConfig, apply_authored_pipeline};

    let mut app = build_editor_viewport_app();
    let config = AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer3d".to_string()),
        rendering_path: None,
        settings: Default::default(),
        features: vec![AcaciaRenderFeatureConfig {
            id: "acacia::bloom".to_string(),
            enabled: true,
            settings: acacia_binary::Table::new(),
            event: None,
            order: None,
        }],
        drawn_pass_tags: Vec::new(),
    };

    apply_authored_pipeline(&mut app.world, &config).expect("authored bloom merges into the editor pipeline");

    let pipeline = app.world.get_resource::<AcaciaRenderer>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let pos = |id: &str| {
        ids.iter()
            .position(|feature_id| *feature_id == id)
            .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
    };

    assert!(
        pos("acacia::bloom") < pos("acacia::tonemap"),
        "authored bloom must draw before tonemap, got {ids:?}"
    );
    assert!(
        ids.contains(&"acacia::composite"),
        "the editor-only composite routing must survive the additive merge, got {ids:?}"
    );
    assert!(
        ids.contains(&"acacia::immediate_overlay"),
        "the editor-only immediate-overlay routing must survive the additive merge, got {ids:?}"
    );
    assert!(
        pipeline.validate().is_ok(),
        "editor viewport pipeline must satisfy every feature dependency after the merge"
    );
}

#[test]
fn an_unavailable_gpu_preserves_the_headless_authoring_world() {
    crate::initialize_editor_registry();
    let mut app = build_editor_viewport_app_with_gpu(None);
    assert!(app.world.get_resource::<GpuDevice>().is_none());
    assert!(app.world.get_resource::<NodeComponentRegistry>().is_some());
    assert!(app.world.get_resource::<AcaciaRenderer>().is_some());
    app.update();
    assert!(app.world.get_resource::<GpuDevice>().is_none());
}
