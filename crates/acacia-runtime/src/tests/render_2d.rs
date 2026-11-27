#[cfg(feature = "acacia-rendering2d")]
use super::*;

#[cfg(all(feature = "acacia-rendering2d", feature = "test-support"))]
fn authored_2d_runtime_config() -> RuntimeConfig {
    let pipeline = acacia_render::PipelineConfig {
        asset_type: Some("AcaciaRendererAsset2D".to_string()),
        rendering_path: None,
        isometric_angle: Some(30.0),
        features: Vec::new(),
    };
    let id = acacia_core::AssetId::from_stable_name("runtime-2d-renderer");
    RuntimeConfig {
        renderers: acacia_loader::RendererManifest {
            renderers: vec![acacia_loader::BakedRenderer {
                id,
                pipeline: pipeline.to_binary().expect("2D renderer payload encodes"),
            }],
            default_camera3d: None,
            default_camera2d: Some(id),
        },
        ..runtime_2d_config()
    }
}

#[cfg(all(
    feature = "acacia-rendering2d",
    any(
        feature = "test-support",
        all(feature = "acacia-rendering3d", not(feature = "server"))
    )
))]
fn app_with_runtime_2d_plugins(config: &RuntimeConfig) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_resource(acacia_render::RenderPipeline::new());
    plugins::packages::apply_runtime_config(&mut app, config);
    app
}

#[cfg(all(feature = "acacia-rendering2d", feature = "test-support"))]
#[test]
fn isometric_angle_from_authored_renderer_is_applied_after_sprite_plugin() {
    let config = authored_2d_runtime_config();
    let mut app = app_with_runtime_2d_plugins(&config);
    apply_project_renderer_merge(&mut app.world, &config)
        .expect("authored 2D renderer merge succeeds");

    let proj = app
        .world
        .get_resource::<acacia_render2d::IsometricProjection>()
        .expect("IsometricProjection resource should be present");
    let expected_cos = 30_f32.to_radians().cos();
    let expected_sin = 30_f32.to_radians().sin();
    assert!(
        (proj.axis.x - expected_cos).abs() < 1e-6,
        "axis.x mismatch: {} vs {expected_cos}",
        proj.axis.x
    );
    assert!(
        (proj.axis.y - expected_sin).abs() < 1e-6,
        "axis.y mismatch: {} vs {expected_sin}",
        proj.axis.y
    );
}

#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
#[test]
fn runtime_2d_group_registers_unified_sprites_feature() {
    let config = runtime_2d_config();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_resource(acacia_render::RenderPipeline::new());
    plugins::packages::apply_runtime_config(&mut app, &config);

    let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
    let features: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let sprites_count = features
        .iter()
        .filter(|id| **id == "acacia::sprites")
        .count();

    assert_eq!(
        sprites_count, 1,
        "runtime 2D group must register one unified 2D feature; features: {features:?}"
    );
    assert!(
        !features.contains(&"acacia::tilemap"),
        "sprite-only 2D runtime should not register a tilemap render feature; features: {features:?}"
    );
    #[cfg(feature = "acacia-tilemap")]
    assert!(
        app.world
            .component_registry()
            .get(acacia_core::ComponentTypeId::of::<acacia_tilemap::Tilemap2D>())
            .is_none()
    );
}

#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "acacia-tilemap",
    not(feature = "server")
))]
#[test]
fn tilemap_package_installs_the_integrated_2d_feature() {
    let mut config = runtime_2d_config();
    config.engine_packages.push("acacia-tilemap".to_string());

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_resource(acacia_render::RenderPipeline::new());
    plugins::packages::apply_runtime_config(&mut app, &config);

    let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
    let features: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    assert_eq!(
        features
            .iter()
            .filter(|id| **id == "acacia::sprites")
            .count(),
        1
    );
    assert!(!features.contains(&"acacia::tilemap"));
    assert!(
        app.world
            .component_registry()
            .get(acacia_core::ComponentTypeId::of::<acacia_tilemap::Tilemap2D>())
            .is_some()
    );
}

#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "acacia-ui",
    feature = "acacia-video",
    not(feature = "server")
))]
#[test]
fn runtime_2d_only_tail_targets_graph_output() {
    let config = runtime_2d_config();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    plugins::base::add_platform_plugins_before_gpu(&mut app, &config);
    plugins::packages::apply_runtime_config(&mut app, &config);
    plugins::tail::add_2d_tail_plugins(&mut app, &config);

    let pipeline = app.world.resource::<acacia_render::RenderPipeline>();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    assert!(
        ids.contains(&"acacia::ui_overlay"),
        "2D-only runtime tail must install UI overlay pass, got {ids:?}"
    );
    pipeline
        .validate()
        .unwrap_or_else(|errors| panic!("2D-only runtime pipeline must validate: {errors:?}"));
}

#[test]
fn runtime_plugin_composition_is_split_from_plugins_root() {
    let plugins_root = include_str!("../plugins.rs");
    let pipeline_src = include_str!("../plugins/pipeline.rs");

    assert!(
        plugins_root.contains("mod pipeline;"),
        "runtime plugins root must register a focused pipeline module"
    );
    assert!(
        plugins_root.contains("pub(crate) use pipeline::add_platform_plugins_for_config;"),
        "runtime plugins root must re-export the pipeline entry point"
    );
    assert!(
        !plugins_root.contains("fn add_standard_platform_plugins("),
        "runtime plugins root must not own standard pipeline composition"
    );
    assert!(
        !plugins_root.contains("fn add_2d_only_platform_plugins("),
        "runtime plugins root must not own 2D-only pipeline composition"
    );
    assert!(
        pipeline_src.contains("fn add_standard_platform_plugins("),
        "pipeline module must own standard runtime plugin composition"
    );
    assert!(
        pipeline_src.contains("fn add_2d_only_platform_plugins("),
        "pipeline module must own 2D-only runtime plugin composition"
    );
}

#[test]
fn runtime_render_package_plugins_are_split_from_render_pipeline() {
    let render_src = include_str!("../plugins/render.rs");
    let render_packages_src = include_str!("../plugins/render/packages.rs");

    assert!(
        render_src.contains("#[path = \"render/packages.rs\"]\nmod packages;"),
        "runtime render entrypoint must load package render composition through a focused module"
    );
    assert!(
        render_src.contains("packages::add_platform_render_plugins_after_gpu(app, config);"),
        "runtime render entrypoint must delegate package render composition"
    );
    assert!(
        render_src.contains("add_core_render_pipeline"),
        "runtime render entrypoint must still own the shared 2D render pipeline helper"
    );
    for marker in [
        "UnlitPlugin",
        "TerrainRenderPlugin3D",
        "AnimationPlugin",
        "VfxRenderPlugin",
    ] {
        assert!(
            !render_src.contains(marker),
            "runtime render entrypoint must not own package render plugin `{marker}`"
        );
        assert!(
            render_packages_src.contains(marker),
            "runtime render package module must own package render plugin `{marker}`"
        );
    }
}

#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
#[test]
fn runtime_2d_render_pipeline_draws_every_camera2d() {
    use acacia_ecs::{GlobalTransform2D, Resource};
    use acacia_gpu::{GpuPlugin, TextureStore};
    use acacia_render::{
        CameraSourceKind, CurrentRenderCamera, FrameTargetDescriptor, RenderGraph,
        RenderOutputPreparers,
    };
    use acacia_render2d::{Camera2D, ScreenSize, SpritePlugin};

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    #[derive(Default)]
    struct PreparedCameras(Vec<CurrentRenderCamera>);
    impl Resource for PreparedCameras {}

    let config = runtime_config_with_packages(&["acacia-rendering2d"]);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(SpritePlugin);
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_resource(RenderGraph::new(16, 16));
    app.add_resource(ScreenSize {
        width: 16,
        height: 16,
    });
    let target = FrameTargetDescriptor::game_view(16, 16)
        .create(&gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());
    app.add_resource(PreparedCameras::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], |world| {
        let camera = *world.resource::<CurrentRenderCamera>();
        world.resource_mut::<PreparedCameras>().0.push(camera);
    });
    app.add_resource(preparers);
    plugins::render::add_core_render_pipeline(&mut app, &config);
    let cameras = [10, -10].map(|priority| {
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            Camera2D {
                priority,
                ..Default::default()
            },
        );
        app.world
            .add_component(entity, GlobalTransform2D::default());
        entity
    });

    app.run_frame(acacia_app::FrameExecution::RenderOnly);
    target
        .render_result()
        .expect("the camera jobs submit their output");
    let prepared = app.world.resource::<PreparedCameras>();
    assert_eq!(
        prepared
            .0
            .iter()
            .map(|camera| camera.entity)
            .collect::<Vec<_>>(),
        [Some(cameras[1]), Some(cameras[0])],
        "the runtime renders each camera once in priority order"
    );
    assert!(
        prepared
            .0
            .iter()
            .all(|camera| camera.kind == Some(CameraSourceKind::Camera2D))
    );
}

#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    not(feature = "server")
))]
#[test]
fn a_mixed_composition_renders_camera2d_jobs_among_camera3d_jobs() {
    use acacia_render::{CameraRenderers, CameraSourceKind, InterleavedCameraJobs};

    let renders_camera2d_jobs = |packages: &[&str]| {
        let app = app_with_runtime_2d_plugins(&runtime_config_with_packages(packages));
        let chain = app
            .world
            .get_resource::<CameraRenderers>()
            .is_some_and(|renderers| {
                renderers
                    .kind_pipeline(CameraSourceKind::Camera2D)
                    .is_some()
            });
        let jobs = app.world.get_resource::<InterleavedCameraJobs>().is_some();
        (jobs, chain)
    };

    assert_eq!(
        renders_camera2d_jobs(&["acacia-rendering2d", "acacia-rendering3d"]),
        (true, true)
    );
    assert_eq!(
        renders_camera2d_jobs(&["acacia-rendering2d"]),
        (false, false)
    );
}

#[test]
fn supplemental_ffi_export_retention_is_split_from_runtime_entrypoint() {
    let ffi_exports_src = include_str!("../ffi_exports.rs");
    let supplemental_src = include_str!("../ffi_exports/supplemental.rs");
    let generated_src = include_str!("../../../../bindings/output/ffi_retain.rs");
    let http_src = include_str!("../../../acacia-http-ffi/src/lib.rs");
    let (_, http_exports) = http_src
        .split_once("acacia_scripting_core::domain_ffi_exports! {")
        .expect("http-ffi must own its domain export table");

    assert!(
        ffi_exports_src.contains("#[path = \"ffi_exports/supplemental.rs\"]\nmod supplemental;"),
        "runtime FFI exports entrypoint must load supplemental retainers through a focused module"
    );
    assert!(
        ffi_exports_src.contains("supplemental::retain_supplemental_ffi_exports();"),
        "runtime FFI exports entrypoint must delegate hand-retained exports"
    );
    assert!(
        ffi_exports_src.contains("retain_generated_ffi_exports();"),
        "runtime FFI exports entrypoint must still retain generated API-described exports"
    );
    for symbol in [
        "acacia_audio_play",
        "acacia_render2d_sprite_renderer_set_flip_x",
        "acacia_particle_death2d_events_read",
        "acacia_terrain_create_tile",
        "acacia_get_last_error",
        "acacia_clear_error",
    ] {
        assert!(
            !supplemental_src.contains(symbol),
            "supplemental FFI retention must not duplicate generated symbol `{symbol}`"
        );
        assert!(
            generated_src.contains(symbol),
            "generated FFI retention must own modeled symbol `{symbol}`"
        );
    }

    // The navigation fixture exports exist only with the `test-fixtures`
    // feature, so supplemental retains them behind that gate alone.
    let (_, navigation_fixtures) = supplemental_src
        .split_once(
            "#[cfg(all(feature = \"internal-navigation\", feature = \"test-fixtures\"))]\nfn retain_navigation_test_exports() {",
        )
        .expect("navigation fixture retention must be gated by the test-fixtures feature");
    let (navigation_fixtures, _) = navigation_fixtures
        .split_once("\n}\n")
        .expect("navigation fixture retention has a body");
    for symbol in [
        "acacia_tiled_nav_bake_test_grid_tile",
        "acacia_tiled_nav_free_test_bytes",
        "acacia_test_world_install",
        "acacia_test_world_uninstall",
    ] {
        assert!(
            navigation_fixtures.contains(symbol),
            "gated navigation fixture retention must own `{symbol}`"
        );
        assert!(
            !ffi_exports_src.contains(symbol) && !generated_src.contains(symbol),
            "navigation fixture `{symbol}` must not be retained outside its gate"
        );
    }

    assert_eq!(
        supplemental_src
            .matches("retain!(acacia_http_ffi::retain_domain_ffi_exports);")
            .count(),
        1,
        "supplemental retention must retain the http-ffi domain table exactly once"
    );
    for symbol in [
        "acacia_http_abi_v1",
        "acacia_http_server_register_pump_callback",
        "acacia_http_server_register_route",
        "acacia_http_server_clear_routes",
        "acacia_http_server_start",
        "acacia_http_server_begin_stop",
        "acacia_http_server_report_fatal_error",
        "acacia_http_server_stop",
        "acacia_http_server_set_ready",
        "acacia_http_server_status",
        "acacia_http_server_bound_address",
        "acacia_http_server_stats",
        "acacia_http_server_request_probe",
        "acacia_http_server_request_copy",
        "acacia_http_server_aborted_drain",
        "acacia_http_server_complete",
    ] {
        assert!(
            http_exports
                .lines()
                .any(|line| line.trim().strip_suffix(',') == Some(symbol)),
            "http-ffi domain export table must own unmodeled symbol `{symbol}`"
        );
        assert!(
            !supplemental_src.contains(symbol),
            "supplemental retention must use the http-ffi domain table for `{symbol}`"
        );
        assert!(
            !ffi_exports_src.contains(symbol) && !generated_src.contains(symbol),
            "http-ffi symbol `{symbol}` must not overlap runtime or generated retention"
        );
    }

    for symbol in [
        "acacia_net_stop",
        "acacia_net_authenticated_abi_v1",
        "acacia_net_managed_validator_revoke_v1",
        "acacia_net_authenticated_identity_v1",
        "acacia_net_server_start",
        "acacia_net_quic_connect_webpki_authenticated_v1",
        "acacia_net_quic_connect_custom_roots_authenticated_v1",
        "acacia_net_quic_connect_pinned_certificate_authenticated_v1",
        "acacia_net_quic_generate_local_development_identity",
        "acacia_net_standalone_create_quic_server_authenticated_v1",
        "acacia_net_standalone_create",
        "acacia_net_standalone_tick",
        "acacia_net_standalone_destroy",
        "acacia_net_local_client_id",
    ] {
        assert!(
            !ffi_exports_src.contains(symbol),
            "runtime FFI exports entrypoint must not own supplemental symbol `{symbol}`"
        );
        assert!(
            supplemental_src.contains(symbol),
            "supplemental FFI export module must own unmodeled symbol `{symbol}`"
        );
        assert!(
            !generated_src.contains(symbol),
            "supplemental symbol `{symbol}` must not overlap generated retention"
        );
    }

    for symbol in [
        "acacia_net_session_status",
        "acacia_net_session_stats",
        "acacia_net_ecs_ir_message_type_id",
        "acacia_net_ecs_ir_set_session",
        "acacia_net_ecs_ir_peer_connected",
        "acacia_net_ecs_ir_peer_disconnected",
        "acacia_net_ecs_ir_disconnect_lease",
        "acacia_net_ecs_ir_disconnect_complete",
        "acacia_net_ecs_ir_push_inbound",
        "acacia_net_ecs_ir_outbound_next_len",
        "acacia_net_ecs_ir_outbound_lease",
        "acacia_net_ecs_ir_outbound_complete",
    ] {
        assert!(
            !supplemental_src.contains(symbol),
            "current supplemental FFI export module must not own generated symbol `{symbol}`"
        );
        assert!(
            generated_src.contains(symbol),
            "generated FFI export module must own modeled symbol `{symbol}`"
        );
    }
}

#[test]
fn windows_runtime_uses_gnu_export_all_for_the_complete_ffi_surface() {
    let build_src = include_str!("../../build.rs");
    assert!(build_src.contains("-Wl,--export-all-symbols"));
    assert!(!build_src.contains("/EXPORT:"));
}
