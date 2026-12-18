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
    // and succeed without an AcaciaRenderer resource present.
    let config = RuntimeConfig::default();
    let mut world = acacia_ecs::World::new();

    apply_project_renderer_merge(&mut world, &config).expect("absent renderer payload must be a no-op");
}

#[cfg(feature = "acacia-rendering")]
#[test]
fn malformed_renderer_payload_is_an_error() {
    // A corrupt baked payload must abort boot rather than silently dropping the
    // authored renderer. `0xFF` is not a valid binary value tag, so decoding
    // fails before the pipeline is ever applied.
    let config = config_with_default_3d_renderer(vec![0xFF, 0x00, 0x13, 0x37]);
    let mut world = acacia_ecs::World::new();

    let error =
        apply_project_renderer_merge(&mut world, &config).expect_err("a malformed renderer payload must fail boot");
    assert!(
        matches!(
            error,
            PlayerCompositionError::MalformedBakedRenderer(acacia_render::RenderConfigError::Binary(
                acacia_binary::BinaryError::Deserialize(_)
            ))
        ),
        "the error must report a malformed payload, got {error}"
    );
}

#[cfg(feature = "acacia-rendering")]
#[test]
fn present_payload_without_constructor_registry_is_an_error() {
    // A build whose render packages registered no feature constructors has a
    // live AcaciaRenderer but no RenderFeatureConstructorRegistry. Applying a
    // baked payload through the empty registry path must fail loudly rather
    // than silently dropping the authored renderer. An empty binary table is a
    // valid, minimal AcaciaRendererConfig (every field defaults), so decoding
    // succeeds and the merge reaches the registry lookup.
    let payload =
        acacia_binary::binary_value::encode(&acacia_binary::Value::Table(acacia_binary::Table::new())).unwrap();
    let config = config_with_default_3d_renderer(payload);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_render::AcaciaRenderer::new());

    let error = apply_project_renderer_merge(&mut world, &config)
        .expect_err("a build without the constructor registry must fail the merge");
    assert!(
        matches!(
            error,
            PlayerCompositionError::ApplyRenderer(acacia_render::RenderConfigError::MissingConstructorRegistry)
        ),
        "the error must report the missing registry, got {error}"
    );
}

/// A feature that only has to be present: the merge tests check which
/// pipeline holds it. It names an event so a renderer can place it.
#[cfg(all(feature = "acacia-rendering", feature = "test-support"))]
struct PresenceFeature(&'static str);

#[cfg(all(feature = "acacia-rendering", feature = "test-support"))]
impl acacia_render::AcaciaRenderFeature for PresenceFeature {
    fn id(&self) -> &'static str {
        self.0
    }
    fn event(&self) -> Option<acacia_render::RenderPassEvent> {
        Some(acacia_render::RenderPassEvent::PostProcessing)
    }
    fn name(&self) -> &str {
        self.0
    }
    fn build(&self, _graph: &mut acacia_render::RenderGraph, _world: &acacia_ecs::World) {}
}

#[cfg(all(feature = "acacia-rendering", feature = "test-support"))]
fn baked_renderer(name: &str, asset_type: &str, feature: &str) -> acacia_loader::BakedRenderer {
    let config = acacia_render::AcaciaRendererConfig {
        asset_type: Some(asset_type.to_string()),
        rendering_path: None,
        isometric_angle: None,
        features: vec![acacia_render::AcaciaRenderFeatureConfig {
            id: feature.to_string(),
            enabled: true,
            settings: acacia_binary::Table::new(),
            event: None,
            order: None,
        }],
    };
    acacia_loader::BakedRenderer {
        id: acacia_core::AssetId::from_stable_name(name),
        pipeline: config.to_binary().expect("a renderer config encodes"),
    }
}

#[cfg(all(feature = "acacia-rendering", feature = "test-support"))]
#[test]
fn other_baked_renderers_of_the_drawn_camera_kind_compose_onto_the_plugin_baseline() {
    // The default 3D renderer adds bloom to the live pipeline and a second 3D
    // renderer adds tonemap. A 3D build leaves the 2D renderer out: its
    // config would not merge onto a pipeline with no 2D pass.
    let default = baked_renderer("default-3d", "AcaciaRenderer3DAsset", "acacia::bloom");
    let tonemapped = baked_renderer("tonemapped-3d", "AcaciaRenderer3DAsset", "acacia::tonemap");
    let sprites = baked_renderer("sprites-2d", "AcaciaRenderer2DAsset", "acacia::sprites");
    let config = RuntimeConfig {
        renderers: acacia_loader::RendererManifest {
            renderers: vec![default.clone(), tonemapped.clone(), sprites.clone()],
            default_camera3d: Some(default.id),
            default_camera2d: Some(sprites.id),
        },
        ..RuntimeConfig::default()
    };
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_render::AcaciaRenderer::new());
    let mut registry = acacia_render::config::RenderFeatureConstructorRegistry::new();
    for id in ["acacia::bloom", "acacia::tonemap", "acacia::sprites"] {
        registry.register(id, move |_settings, _context| {
            Ok(Box::new(PresenceFeature(id)) as Box<dyn acacia_render::AcaciaRenderFeature>)
        });
    }
    world.insert_resource(registry);

    apply_project_renderer_merge(&mut world, &config).expect("every baked renderer of the drawn camera kind composes");

    let live = world.resource::<acacia_render::AcaciaRenderer>();
    assert!(live.has_feature("acacia::bloom"));
    assert!(!live.has_feature("acacia::tonemap"));
    let renderers = world.resource::<acacia_render::CameraRenderers>();
    let second = renderers
        .renderer(tonemapped.id)
        .expect("the second 3D renderer is composed");
    assert!(second.has_feature("acacia::tonemap"));
    assert!(
        !second.has_feature("acacia::bloom"),
        "a camera renderer composes onto the plugin baseline, not the default renderer"
    );
    assert!(
        renderers.renderer(default.id).is_none(),
        "the default renderer draws through the live pipeline"
    );
    assert!(renderers.renderer(sprites.id).is_none());
    assert_eq!(
        renderers.resolve(None, Some(acacia_render::CameraSourceKind::Camera3D)),
        acacia_core::AssetReferenceResolution::ProjectDefault(default.id)
    );
}

#[cfg(all(feature = "acacia-rendering", feature = "test-support"))]
#[test]
fn camera_renderer_defaults_use_each_kinds_actual_pipeline() {
    use acacia_core::AssetReferenceResolution;
    use acacia_render::{AcaciaRenderer, CameraRenderers, CameraSourceKind};

    let main = baked_renderer("main-3d", "AcaciaRenderer3DAsset", "acacia::bloom");
    let sprites = baked_renderer("default-2d", "AcaciaRenderer2DAsset", "acacia::sprites");
    let config = RuntimeConfig {
        renderers: acacia_loader::RendererManifest {
            renderers: vec![main.clone(), sprites.clone()],
            default_camera3d: Some(main.id),
            default_camera2d: Some(sprites.id),
        },
        ..RuntimeConfig::default()
    };
    let mut world = acacia_ecs::World::new();
    world.insert_resource(AcaciaRenderer::new());
    let mut renderers = CameraRenderers::default();
    let mut builtin_2d = AcaciaRenderer::new();
    builtin_2d.add_feature(Box::new(PresenceFeature("builtin-2d")));
    builtin_2d.add_feature(Box::new(PresenceFeature("acacia::sprites")));
    renderers.insert_kind(CameraSourceKind::Camera2D, builtin_2d);
    world.insert_resource(renderers);
    let mut registry = acacia_render::config::RenderFeatureConstructorRegistry::new();
    for id in ["acacia::bloom", "acacia::sprites"] {
        registry.register(id, move |_, _| Ok(Box::new(PresenceFeature(id))));
    }
    world.insert_resource(registry);
    apply_project_renderer_merge(&mut world, &config).unwrap();
    let renderers = world.resource::<CameraRenderers>();
    assert_eq!(
        renderers.resolve(None, Some(CameraSourceKind::Camera2D)),
        AssetReferenceResolution::ProjectDefault(sprites.id)
    );
    assert_eq!(
        renderers.resolve(None, Some(CameraSourceKind::Camera3D)),
        AssetReferenceResolution::ProjectDefault(main.id)
    );
    let pipeline = renderers.renderer(sprites.id).unwrap();
    assert!(pipeline.has_feature("builtin-2d"));
    assert!(pipeline.has_feature("acacia::sprites"));
    assert!(!pipeline.has_feature("acacia::bloom"));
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
        app.world.get_resource::<acacia_video::VideoState>().is_some(),
        "a shipped runtime must install video playback state"
    );

    // Compile-time guard that the shipped runtime enables acacia-video's UI
    // surface. The crate's own tests cover extension registration.
    let _ui_surface = (acacia_video::VideoUIExtension, acacia_video::ui::video_ui_bind_pump);
}

#[cfg(all(
    feature = "acacia-video",
    feature = "acacia-rendering",
    not(feature = "server"),
    target_os = "linux"
))]
#[test]
fn the_renderer_device_puts_vulkan_video_ahead_of_the_software_decoder() {
    use std::io::{self, Write};
    use std::sync::{Arc, Mutex, Once};

    struct StubVulkanBackend;

    impl acacia_video::DecodeBackend for StubVulkanBackend {
        fn id(&self) -> acacia_video::BackendId {
            acacia_video::BackendId::Vulkan
        }

        fn probe(&self, _request: &acacia_video::DecodeRequest) -> Result<(), acacia_video::Unsupported> {
            Err(acacia_video::Unsupported::NoDeviceSupport("stub".to_owned()))
        }

        fn open(
            &self,
            _source: Arc<dyn acacia_video::source::VideoSource>,
            _options: acacia_video::DecodeOptions,
        ) -> Result<Box<dyn acacia_video::VideoDecoder>, acacia_video::VideoError> {
            Err(acacia_video::VideoError::Unsupported("stub".to_owned()))
        }
    }

    #[derive(Clone, Default)]
    struct CapturedWarnings(Arc<Mutex<Vec<u8>>>);

    impl Write for CapturedWarnings {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let _vulkan_ctor: fn(&acacia_gpu::GpuDevice) -> acacia_video_vulkan::VulkanBackend =
        acacia_video_vulkan::VulkanBackend::new;

    let video_config = runtime_config_with_packages(&["acacia-video"]);
    plugins::base::install_video_backends(&App::new(), &video_config);

    let once = Once::new();
    plugins::base::install_video_backends_once(&once, &runtime_config_with_packages(&["acacia-core"]), || {
        panic!("package gate must stop before building backends");
    });
    assert!(!once.is_completed());

    plugins::base::install_video_backends_once(&once, &video_config, || None);
    assert!(!once.is_completed(), "an app without a device leaves the guard open");

    let backend = || -> Option<Vec<Arc<dyn acacia_video::DecodeBackend>>> { Some(vec![Arc::new(StubVulkanBackend)]) };
    plugins::base::install_video_backends_once(&once, &video_config, backend);
    assert!(once.is_completed());

    let registry = acacia_video::default_registry().expect("the installed list builds a registry");
    assert_eq!(
        registry.ids(),
        [acacia_video::BackendId::Vulkan, acacia_video::BackendId::Av1Software]
    );

    let warnings = CapturedWarnings::default();
    let writer = warnings.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .without_time()
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        let late_once = Once::new();
        plugins::base::install_video_backends_once(&late_once, &video_config, backend);
    });
    let logged = String::from_utf8(warnings.0.lock().unwrap().clone()).expect("utf8 warning");
    assert!(
        logged.contains("hardware video decode is off:"),
        "failed install must warn and keep the active registry, got {logged:?}"
    );
}

#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    feature = "acacia-ui",
    not(feature = "server")
))]
#[test]
fn a_mixed_composition_draws_ui_in_the_jobs_of_both_camera_kinds() {
    use acacia_render::{AcaciaRenderer, CameraRenderers, CameraSourceKind};

    let config = runtime_config_with_packages(&[
        "acacia-core",
        "acacia-input",
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-rendering3d",
        "acacia-ui",
    ]);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    plugins::base::add_platform_plugins_before_gpu(&mut app, &config);
    plugins::render::add_platform_plugins_after_gpu(&mut app, &config);

    let ids = |pipeline: &AcaciaRenderer| -> Vec<&'static str> {
        pipeline.feature_info().iter().map(|info| info.id).collect()
    };
    let live = ids(&app.world.resource::<AcaciaRenderer>());
    let camera2d = app
        .world
        .get_resource::<CameraRenderers>()
        .and_then(|renderers| renderers.kind_renderer(CameraSourceKind::Camera2D).map(ids));
    assert!(
        live.contains(&"acacia::ui_screen_camera")
            && camera2d.as_ref().is_some_and(|chain| {
                chain.contains(&"acacia::ui_world_space") && chain.contains(&"acacia::ui_screen_camera")
            }),
        "the Camera3D pipeline is {live:?} and the Camera2D chain {camera2d:?}; both need \
         world and camera UI"
    );
}
