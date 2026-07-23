use super::*;

#[cfg(all(not(target_arch = "wasm32"), feature = "acacia-render"))]
#[test]
fn absent_renderer_payload_is_a_noop() {
    // A project that never authored a camera renderer bakes no payload. The
    // boot merge must leave the plugin-assembled default pipeline untouched
    // and succeed without a RenderPipeline resource present.
    let config = RuntimeConfig {
        renderer_pipeline: None,
        ..RuntimeConfig::default()
    };
    let mut world = acacia_ecs::World::new();

    apply_project_renderer_merge(&mut world, &config)
        .expect("absent renderer payload must be a no-op");
}

#[cfg(all(not(target_arch = "wasm32"), feature = "acacia-render"))]
#[test]
fn malformed_renderer_payload_is_a_startup_error() {
    // A corrupt baked payload must abort boot with a Startup error rather than
    // silently dropping the authored renderer. `0xFF` is not a valid binary
    // value tag, so decoding fails before the pipeline is ever applied.
    let config = RuntimeConfig {
        renderer_pipeline: Some(vec![0xFF, 0x00, 0x13, 0x37]),
        ..RuntimeConfig::default()
    };
    let mut world = acacia_ecs::World::new();

    let error = apply_project_renderer_merge(&mut world, &config)
        .expect_err("a malformed renderer payload must fail boot");
    assert!(
        matches!(error, RuntimeError::Startup(_)),
        "a malformed renderer payload must surface as a Startup error, got {error:?}"
    );
    assert!(
        error.to_string().contains("malformed"),
        "the Startup error must name the malformed payload, got {error}"
    );
}

#[cfg(all(feature = "acacia-video", not(feature = "server")))]
#[test]
fn platform_plugins_register_video_player_descriptor() {
    // The data-only plugin assembly every boot path runs before loading the
    // startup scene must register the `VideoPlayer` descriptor, or a built
    // game silently drops a `VideoPlayer` node at canonicalization and the
    // whole startup-scene load aborts with `UnknownComponent`.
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

    let registry = app
        .world
        .get_resource::<acacia_node::NodeComponentRegistry>()
        .expect("NodePlugin installs the component registry");
    assert!(
        registry.get_by_name("VideoPlayer").is_some(),
        "a shipped runtime must register the VideoPlayer descriptor so a \
             scene authored with one loads instead of failing"
    );

    // Compile-time guard that the runtime enables acacia-video's `ui`
    // feature, not just `world`. The `ui` module -- and these systems that
    // drive the `<Video>` element -- only exist when `ui` is compiled in,
    // so if the dep ever regresses to `default-features = false, features =
    // ["world"]`, this reference stops compiling and the regression is
    // caught here. (acacia-video's own tests cover that the systems
    // actually register on `App`; this only pins the feature on for the
    // shipped runtime.)
    let _ui_systems = (
        acacia_video::ui::ui_video_system,
        acacia_video::ui::video_ui_bind_system,
    );
}
