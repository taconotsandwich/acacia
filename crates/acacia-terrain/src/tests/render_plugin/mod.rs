use super::*;

#[test]
fn plugin_no_op_without_render_pipeline_does_not_panic() {
    let mut app = App::new();
    app.add_plugin(TerrainRenderPlugin3D);
    // No `RenderPipeline` was inserted — the plugin must not
    // panic, and `TerrainDebugSettings` must still be installed
    // so authoring tools can probe it.
    assert!(app.world.get_resource::<TerrainDebugSettings>().is_some());
}

#[test]
fn plugin_registers_terrain_gpu_storage_component() {
    let mut app = App::new();
    app.add_plugin(TerrainRenderPlugin3D);
    // `allocate_terrain_gpu_storage_system` calls
    // `World::add_component::<TerrainGpuStorage>`, which panics for
    // unregistered component types; only this plugin can register it
    // because the data-only `TerrainPlugin3D` omits the GPU half.
    let tid = acacia_core::ComponentTypeId::of::<TerrainGpuStorage>();
    assert!(app.world.component_registry().get(tid).is_some());
}

#[test]
fn plugin_registers_all_render_features_when_pipeline_present() {
    let mut app = App::new();
    app.add_resource(RenderPipeline::new());
    app.add_plugin(TerrainRenderPlugin3D);
    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
    for expected in [
        "acacia::terrain_forward",
        "acacia::terrain_gbuffer",
        "acacia::terrain_shadow",
        "acacia::terrain_debug_lod",
    ] {
        assert!(
            ids.contains(&expected),
            "TerrainRenderPlugin3D failed to register {expected}; got {ids:?}",
        );
    }
    assert_eq!(pipeline.feature_count(), 4);
}

#[test]
fn plugin_preserves_existing_debug_settings() {
    let mut app = App::new();
    app.add_resource(TerrainDebugSettings { lod_overlay: true });
    app.add_resource(RenderPipeline::new());
    app.add_plugin(TerrainRenderPlugin3D);
    // The existing resource should not be overwritten by the
    // plugin's default-insert path.
    let settings = app.world.get_resource::<TerrainDebugSettings>().unwrap();
    assert!(settings.lod_overlay);
}

#[test]
fn plugin_default_debug_settings_have_lod_overlay_off() {
    // Documented release-safe default: lod_overlay = false so the
    // debug pipeline never executes by accident.
    let mut app = App::new();
    app.add_plugin(TerrainRenderPlugin3D);
    let settings = app.world.get_resource::<TerrainDebugSettings>().unwrap();
    assert!(!settings.lod_overlay);
}

#[test]
fn plugin_installs_default_render_settings() {
    // Spec §5 / §11 defaults: triplanar off, threshold 0.5,
    // sharpness 4.0, DEBUG_LOD overlay off. `TerrainRenderPlugin3D`
    // is the install site so the runtime always sees a resource;
    // the draw loop's `unwrap_or_default()` is the belt-and-braces
    // fallback for tests that skip the render plugin.
    let mut app = App::new();
    app.add_plugin(TerrainRenderPlugin3D);
    let settings = app.world.get_resource::<TerrainRenderSettings>().unwrap();
    assert!(!settings.enable_triplanar);
    assert_eq!(settings.triplanar_threshold, 0.5);
    assert_eq!(settings.triplanar_sharpness, 4.0);
    assert!(!settings.debug_lod_overlay);
}

#[test]
fn plugin_preserves_existing_render_settings() {
    // A downstream embedder may insert custom values *before*
    // adding the plugin; the plugin must not stomp them with
    // defaults. Mirrors the `lod_overlay = true` preservation
    // test for `TerrainDebugSettings`.
    let mut app = App::new();
    app.add_resource(TerrainRenderSettings {
        enable_triplanar: true,
        triplanar_threshold: 0.33,
        triplanar_sharpness: 7.0,
        debug_lod_overlay: true,
    });
    app.add_plugin(TerrainRenderPlugin3D);
    let settings = app.world.get_resource::<TerrainRenderSettings>().unwrap();
    assert!(settings.enable_triplanar);
    assert_eq!(settings.triplanar_threshold, 0.33);
    assert_eq!(settings.triplanar_sharpness, 7.0);
    assert!(settings.debug_lod_overlay);
}

#[test]
fn terrain_shadow_feature_is_ordered_between_mesh_shadows_and_gbuffer() {
    let mut app = App::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_material::shadow_feature::ShadowFeature));
    app.add_resource(pipeline);
    app.add_plugin(TerrainRenderPlugin3D);
    let pipeline = app.world.resource::<RenderPipeline>();
    let mesh = pipeline.feature_index("acacia::shadow_csm").unwrap();
    let terrain = pipeline.feature_index("acacia::terrain_shadow").unwrap();
    let gbuffer = pipeline.feature_index("acacia::terrain_gbuffer").unwrap();
    assert!(
        mesh < terrain && terrain < gbuffer,
        "terrain shadow producer must join the canonical order before receivers"
    );
}
