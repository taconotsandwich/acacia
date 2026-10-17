use super::*;

/// A config whose Camera3D default is one baked renderer with `pipeline`.
#[cfg(feature = "acacia-rendering")]
fn config_with_default_3d_renderer(pipeline: Vec<u8>) -> RuntimeConfig {
    let id = acacia_core::AssetId::from_stable_name("runtime-test-renderer");
    RuntimeConfig {
        renderers: acacia_loader::RendererManifest {
            renderers: vec![acacia_loader::BakedRenderer { id, pipeline }],
            default_camera3d: Some(id),
            default_camera2d: None,
        },
        ..RuntimeConfig::default()
    }
}

#[cfg(feature = "acacia-rendering")]
#[test]
fn absent_renderer_payload_is_a_noop() {
    // A project that never authored a camera renderer bakes no payload. The
    // boot merge must leave the plugin-assembled default pipeline untouched
    // and succeed without a RenderPipeline resource present.
    let config = RuntimeConfig::default();
    let mut world = acacia_ecs::World::new();

    apply_project_renderer_merge(&mut world, &config)
        .expect("absent renderer payload must be a no-op");
}

#[cfg(feature = "acacia-rendering")]
#[test]
fn malformed_renderer_payload_is_an_error() {
    // A corrupt baked payload must abort boot rather than silently dropping the
    // authored renderer. `0xFF` is not a valid binary value tag, so decoding
    // fails before the pipeline is ever applied. The merge returns the portable
    // String error type (`RuntimeError::Startup` is absent on wasm).
    let config = config_with_default_3d_renderer(vec![0xFF, 0x00, 0x13, 0x37]);
    let mut world = acacia_ecs::World::new();

    let error = apply_project_renderer_merge(&mut world, &config)
        .expect_err("a malformed renderer payload must fail boot");
    assert!(
        error.contains("malformed"),
        "the error must name the malformed payload, got {error}"
    );
}

#[cfg(feature = "acacia-rendering")]
#[test]
fn present_payload_without_constructor_registry_is_an_error() {
    // A build whose render packages registered no feature constructors has a
    // live RenderPipeline but no RenderFeatureConstructorRegistry. Applying a
    // baked payload through the empty registry path must fail loudly rather
    // than silently dropping the authored renderer. An empty binary table is a
    // valid, minimal PipelineConfig (every field defaults), so decoding
    // succeeds and the merge reaches the registry lookup.
    let payload = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(
        acacia_binary::Table::new(),
    ));
    let config = config_with_default_3d_renderer(payload);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_render::RenderPipeline::new());

    let error = apply_project_renderer_merge(&mut world, &config)
        .expect_err("a build without the constructor registry must fail the merge");
    assert!(
        error.contains("RenderFeatureConstructorRegistry"),
        "the error must name the missing registry, got {error}"
    );
}

#[cfg(all(feature = "acacia-video", not(feature = "server")))]
#[test]
fn platform_plugins_install_video_ui_runtime() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let config = runtime_config_with_packages(&[
        "acacia-core",
        "acacia-input",
        "acacia-ui",
        "acacia-audio",
        "acacia-video",
    ]);
    plugins::base::add_platform_plugins_before_gpu(&mut app, &config);

    assert!(
        app.world
            .get_resource::<acacia_video::VideoState>()
            .is_some(),
        "a shipped runtime must install video playback state"
    );

    // Compile-time guard that the shipped runtime enables acacia-video's UI
    // surface. The crate's own tests cover extension registration.
    let _ui_surface = (
        acacia_video::VideoUiExtension,
        acacia_video::ui::video_ui_bind_pump,
    );
}
