#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
use super::*;

#[cfg(all(feature = "acacia-rendering2d", feature = "test-support", not(feature = "server")))]
fn authored_2d_runtime_config() -> RuntimeConfig {
    let pipeline = acacia_render::AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer2d".to_string()),
        rendering_path: None,
        settings: acacia_binary::Table::from([("isometric_angle".to_owned(), acacia_binary::Value::Float(30.0))]),
        features: Vec::new(),
        drawn_pass_tags: Vec::new(),
    };
    let id = acacia_core::AssetId::from_stable_name("runtime-2d-renderer");
    RuntimeConfig {
        renderers: acacia_loader::RendererManifest {
            renderers: vec![acacia_loader::BakedRenderer {
                id,
                pipeline: pipeline.to_binary().expect("2D renderer payload encodes"),
            }],
            defaults: vec![id],
            quality_levels: Vec::new(),
        },
        ..runtime_2d_config()
    }
}

#[cfg(all(
    feature = "acacia-rendering2d",
    not(feature = "server"),
    any(feature = "test-support", feature = "acacia-rendering3d")
))]
fn app_with_runtime_2d_plugins(config: &RuntimeConfig) -> App {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(acacia_render::AcaciaRenderer::new());
    plugins::packages::apply_runtime_config(&mut app, config);
    app
}

#[cfg(all(feature = "acacia-rendering2d", feature = "test-support", not(feature = "server")))]
#[test]
fn isometric_angle_from_authored_renderer_is_applied_after_sprite_plugin() {
    let config = authored_2d_runtime_config();
    let mut app = app_with_runtime_2d_plugins(&config);
    crate::player_composition::PlayerComposition { config }
        .apply_renderers(&mut app)
        .expect("the authored 2D renderer assembles");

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

#[cfg(all(feature = "acacia-rendering2d", feature = "test-support", not(feature = "server")))]
#[test]
fn changed_2d_renderer_defaults_reach_a_running_game() {
    use acacia_binary::{Table, Value};
    use acacia_core::AssetId;
    use acacia_loader::{BakedQualityLevel, BakedRenderer, RendererManifest};
    use acacia_render::AcaciaRendererConfig;
    use acacia_render2d::engine::PixelPerfectDefaults;
    use acacia_render2d::{PixelSnapMode, PixelUpscaleFilter, PixelsPerUnit};

    let bake = |name: &str, ppu: f64, snap: i64, filter: i64| {
        let id = AssetId::from_stable_name(name);
        let pipeline = AcaciaRendererConfig {
            asset_type: Some("acacia.render.renderer2d".to_string()),
            rendering_path: None,
            settings: Table::from([
                ("pixels_per_unit".to_owned(), Value::Float(ppu)),
                ("pixel_snap_mode".to_owned(), Value::Integer(snap)),
                ("upscale_filter".to_owned(), Value::Integer(filter)),
            ]),
            features: Vec::new(),
            drawn_pass_tags: Vec::new(),
        };
        BakedRenderer {
            id,
            pipeline: pipeline.to_binary().expect("2D renderer payload encodes"),
        }
    };

    let initial = bake("runtime-2d-initial", 16.0, 2, 1);
    let updated = bake("runtime-2d-updated", 32.0, 1, 2);
    let quality_renderer = bake("runtime-2d-quality", 64.0, 0, 0);

    let initial_config = RuntimeConfig {
        renderers: RendererManifest {
            renderers: vec![initial.clone(), quality_renderer.clone()],
            defaults: vec![initial.id],
            quality_levels: vec![
                BakedQualityLevel {
                    defaults: vec![quality_renderer.id],
                    substitutions: Vec::new(),
                },
                BakedQualityLevel::default(),
            ],
        },
        ..runtime_2d_config()
    };
    let mut app = app_with_runtime_2d_plugins(&initial_config);
    app.add_plugin(acacia_render::RenderCorePlugin);
    crate::player_composition::PlayerComposition { config: initial_config }
        .apply_renderers(&mut app)
        .expect("initial authored 2D renderer assembles");

    assert_eq!(app.world.resource::<PixelsPerUnit>().value(), 16.0);
    assert_eq!(
        *app.world.resource::<PixelPerfectDefaults>(),
        PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::Vertex,
            upscale_filter: PixelUpscaleFilter::SharpBilinear,
        }
    );

    // Switching quality levels on the running game updates all three defaults on the next frame.
    app.world
        .resource_mut::<acacia_render::CameraRenderers>()
        .set_quality_level(Some(0))
        .expect("quality level 0 exists");
    app.run_frame(acacia_app::FrameExecution::UpdateOnly);

    assert_eq!(app.world.resource::<PixelsPerUnit>().value(), 64.0);
    assert_eq!(
        *app.world.resource::<PixelPerfectDefaults>(),
        PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::None,
            upscale_filter: PixelUpscaleFilter::Nearest,
        }
    );

    // Re-applying a changed project manifest updates all three defaults live on the running game.
    app.world
        .resource_mut::<acacia_render::CameraRenderers>()
        .set_quality_level(None)
        .expect("automatic quality level resets");
    let updated_config = RuntimeConfig {
        renderers: RendererManifest {
            renderers: vec![updated.clone()],
            defaults: vec![updated.id],
            quality_levels: Vec::new(),
        },
        ..runtime_2d_config()
    };
    crate::player_composition::PlayerComposition { config: updated_config }
        .apply_renderers(&mut app)
        .expect("updated authored 2D renderer assembles");

    assert_eq!(app.world.resource::<PixelsPerUnit>().value(), 32.0);
    assert_eq!(
        *app.world.resource::<PixelPerfectDefaults>(),
        PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::Transform,
            upscale_filter: PixelUpscaleFilter::Linear,
        }
    );
}

#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
#[test]
fn a_host_bakes_against_the_features_the_2d_plugins_register() {
    let config = runtime_config_with_packages(&["acacia-rendering", "acacia-rendering2d"]);
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(acacia_render::AcaciaRenderer::new());
    plugins::packages::apply_runtime_config(&mut app, &config);
    let ids = |registry: &acacia_render::config::RenderFeatureConstructorRegistry| {
        registry
            .descriptors()
            .iter()
            .map(|descriptor| (descriptor.id(), descriptor.asset_type()))
            .collect::<Vec<_>>()
    };
    let registered = app
        .world
        .resource::<acacia_render::config::RenderFeatureConstructorRegistry>();

    assert_eq!(
        ids(&crate::render_feature_registry(&config.engine_packages)),
        ids(&registered)
    );
    assert!(!ids(&registered).is_empty());
}

#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
#[test]
fn runtime_2d_group_registers_unified_sprites_feature() {
    let config = runtime_2d_config();

    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(acacia_render::AcaciaRenderer::new());
    plugins::packages::apply_runtime_config(&mut app, &config);

    let pipeline = app.world.resource::<acacia_render::AcaciaRenderer>();
    let features: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let sprites_count = features.iter().filter(|id| **id == "acacia::sprites").count();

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

#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-tilemap", not(feature = "server")))]
#[test]
fn tilemap_package_installs_the_integrated_2d_feature() {
    let mut config = runtime_2d_config();
    config.engine_packages.push("acacia-tilemap".to_string());

    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(acacia_render::AcaciaRenderer::new());
    plugins::packages::apply_runtime_config(&mut app, &config);

    let pipeline = app.world.resource::<acacia_render::AcaciaRenderer>();
    let features: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    assert_eq!(features.iter().filter(|id| **id == "acacia::sprites").count(), 1);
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
    app.add_plugins(acacia_app::MinimalPlugins);
    plugins::base::add_platform_plugins_before_gpu(&mut app, &config);
    plugins::packages::apply_runtime_config(&mut app, &config);
    plugins::tail::add_2d_tail_plugins(&mut app, &config);

    let pipeline = app.world.resource::<acacia_render::AcaciaRenderer>();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    assert!(
        ids.contains(&"acacia::ui_overlay"),
        "2D-only runtime tail must install UI overlay pass, got {ids:?}"
    );
    pipeline
        .validate()
        .unwrap_or_else(|errors| panic!("2D-only runtime pipeline must validate: {errors:?}"));
}

#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
#[test]
fn runtime_2d_render_pipeline_draws_every_camera2d() {
    use acacia_ecs::{Resource, WorldTransform2D};
    use acacia_gpu::{GpuPlugin, TextureStore};
    use acacia_render::{
        CameraSourceKind, CurrentRenderCamera, FrameTargetDescriptor, RenderOutputPreparers, engine::RhiRenderGraph,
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
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(SpritePlugin);
    GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_resource(RhiRenderGraph::new(16, 16));
    app.add_resource(ScreenSize::new(16, 16));
    let target = FrameTargetDescriptor::game_view(16, 16).create(&gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());
    app.add_resource(PreparedCameras::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], |world| {
        let camera = *world.resource::<CurrentRenderCamera>();
        world.resource_mut::<PreparedCameras>().0.push(camera);
    });
    app.add_resource(preparers);
    plugins::render::add_core_render_pipeline(&mut app, &config);
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
    let cameras = [10, -10].map(|priority| {
        let entity = app.world.spawn();
        app.world
            .add_component(entity, Camera2D::default().with_priority(priority));
        app.world.add_component(entity, WorldTransform2D::default());
        entity
    });

    app.run_frame(acacia_app::FrameExecution::RenderOnly);
    target.render_result().expect("the camera jobs submit their output");
    let prepared = app.world.resource::<PreparedCameras>();
    assert_eq!(
        prepared.0.iter().map(|camera| camera.entity).collect::<Vec<_>>(),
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
    use acacia_render::{CameraRenderers, CameraSourceKind};

    let renders_camera2d_jobs = |packages: &[&str]| {
        let app = app_with_runtime_2d_plugins(&runtime_config_with_packages(packages));
        let renderers = app.world.get_resource::<CameraRenderers>();
        let jobs = renderers
            .as_deref()
            .is_some_and(|renderers| renderers.kind_cameras(CameraSourceKind::Camera2D).is_some());
        let chain = renderers
            .as_deref()
            .is_some_and(|renderers| renderers.kind_renderer(CameraSourceKind::Camera2D).is_some());
        (jobs, chain)
    };

    assert_eq!(
        renders_camera2d_jobs(&["acacia-rendering2d", "acacia-rendering3d"]),
        (true, true)
    );
    assert_eq!(renders_camera2d_jobs(&["acacia-rendering2d"]), (false, false));
}

/// Managed code resolves its imports from the program image. The runtime
/// keeps them there through bindgen's generated retention and through
/// `package_ffi::register`, which keeps each package's domain table; on Linux
/// the build script exports `acacia_*` from this test executable as it does
/// from the player. Each group links under the feature named on it.
#[cfg(all(feature = "scripting", target_os = "linux"))]
#[test]
fn ffi_export_retention_routes_through_bindgen_and_package_ffi() {
    let imports: &[&[&str]] = &[
        &[
            "acacia_ffi_main_program_marker",
            "acacia_error_get_last",
            "acacia_error_clear",
            "acacia_application_native_library_directory",
            "acacia_application_native_resource_directory",
            "acacia_script_quarantine_count",
            "acacia_script_quarantine_get_name",
        ],
        #[cfg(feature = "test-fixtures")]
        &[
            "acacia_test_package_ffi_register",
            "acacia_test_world_install",
            "acacia_test_world_register_component",
            "acacia_test_world_uninstall",
            "acacia_test_world_load_float_curve",
        ],
        #[cfg(all(feature = "test-fixtures", feature = "acacia-rendering"))]
        &[
            "acacia_test_world_assemble_renderers",
            "acacia_test_world_drain_dropped_handles",
        ],
        #[cfg(all(feature = "test-fixtures", feature = "acacia-compute"))]
        &[
            "acacia_test_compute_readback_world_install",
            "acacia_test_compute_readback_world_uninstall",
            "acacia_test_compute_readback_step",
            "acacia_test_compute_readback_fill_texture",
        ],
        #[cfg(all(feature = "test-fixtures", any(feature = "dimension-2d", feature = "dimension-3d")))]
        &["acacia_test_world_load_zone_profile"],
        #[cfg(feature = "test-fixtures")]
        SCRIPT_HARNESS_EXPORTS,
        #[cfg(all(feature = "test-fixtures", feature = "authoring"))]
        SCRIPT_HARNESS_AUTHORING_EXPORTS,
        #[cfg(feature = "acacia-audio")]
        &["acacia_audio_play"],
        #[cfg(feature = "acacia-rendering2d")]
        &["acacia_sprite_renderer_set_flip_x"],
        #[cfg(feature = "acacia-particles2d")]
        &["acacia_particle_system2d_play"],
        #[cfg(feature = "acacia-terrain3d")]
        &["acacia_terrain3d_create_tile"],
        #[cfg(feature = "acacia-http-server")]
        &[
            "acacia_http_server_abi",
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
        ],
        #[cfg(feature = "acacia-networking")]
        &[
            "acacia_net_stop",
            "acacia_net_authenticated_abi",
            "acacia_net_server_start",
            "acacia_net_standalone_create",
            "acacia_net_session_status",
            "acacia_net_session_stats",
            "acacia_net_replication_message_type_id",
            "acacia_net_replication_set_session",
            "acacia_net_replication_peer_connected",
            "acacia_net_replication_peer_disconnected",
            "acacia_net_replication_disconnect_lease",
            "acacia_net_replication_disconnect_complete",
            "acacia_net_replication_push_inbound",
            "acacia_net_replication_outbound_next_len",
            "acacia_net_replication_outbound_lease",
            "acacia_net_replication_outbound_complete",
        ],
    ];

    crate::retain_managed_pinvoke_exports();
    let unexported = imports
        .iter()
        .flat_map(|group| group.iter())
        .filter(|symbol| !main_program_exports(symbol))
        .collect::<Vec<_>>();
    assert!(
        unexported.is_empty(),
        "the program image must export every retained managed import: {unexported:?}"
    );
}

/// The script harness exports, which C# script tests drive and a player
/// never calls.
#[cfg(all(feature = "scripting", target_os = "linux"))]
const SCRIPT_HARNESS_EXPORTS: &[&str] = &[
    "acacia_script_harness_install",
    "acacia_script_harness_uninstall",
    "acacia_script_harness_set_delta_time",
    "acacia_script_harness_set_unscaled_delta_time",
    "acacia_script_harness_set_fixed_delta_time",
    "acacia_script_harness_update",
    "acacia_script_harness_fixed_update",
    "acacia_script_harness_late_update",
    "acacia_script_harness_application_signal",
    "acacia_script_harness_destroy",
    "acacia_script_harness_insert_resource",
];

/// The script harness export only an editor-side build with `authoring`
/// carries: it adds a component as the editor's Add Component does.
#[cfg(all(feature = "scripting", target_os = "linux"))]
const SCRIPT_HARNESS_AUTHORING_EXPORTS: &[&str] = &["acacia_script_harness_add_component"];

/// A build without `test-fixtures`, as every player is, retains the managed
/// imports and exports none of the script harness.
#[cfg(all(feature = "scripting", not(feature = "test-fixtures"), target_os = "linux"))]
#[test]
fn a_build_without_test_fixtures_exports_no_script_harness_symbol() {
    crate::retain_managed_pinvoke_exports();
    let exported = SCRIPT_HARNESS_EXPORTS
        .iter()
        .chain(SCRIPT_HARNESS_AUTHORING_EXPORTS)
        .filter(|symbol| main_program_exports(symbol))
        .collect::<Vec<_>>();
    assert!(
        exported.is_empty(),
        "a build without test-fixtures must not export the script harness: {exported:?}"
    );
    assert!(main_program_exports("acacia_script_exchange"));
}

/// The test library an install ships builds with `test-fixtures` and without
/// `authoring`: it exports the script harness but not its editor-only export.
#[cfg(all(
    feature = "scripting",
    feature = "test-fixtures",
    not(feature = "authoring"),
    target_os = "linux"
))]
#[test]
fn a_test_fixtures_build_without_authoring_exports_no_authoring_harness_symbol() {
    crate::retain_managed_pinvoke_exports();
    let exported = SCRIPT_HARNESS_AUTHORING_EXPORTS
        .iter()
        .filter(|symbol| main_program_exports(symbol))
        .collect::<Vec<_>>();
    assert!(
        exported.is_empty(),
        "a build without authoring must not export the harness's authoring: {exported:?}"
    );
    assert!(main_program_exports("acacia_script_harness_install"));
}

#[cfg(all(feature = "scripting", target_os = "linux"))]
fn main_program_exports(symbol: &str) -> bool {
    let name = std::ffi::CString::new(symbol).expect("an export name holds no NUL");
    // SAFETY: the address is only tested for presence and is never called or
    // read through, so a raw pointer stands for the export's real type.
    let lookup =
        unsafe { acacia_dylib::main_program_symbol_value::<*const std::ffi::c_void>(name.as_bytes_with_nul()) };
    lookup.expect("the main program image is searchable").is_some()
}
