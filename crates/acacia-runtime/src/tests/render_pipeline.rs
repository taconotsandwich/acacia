use super::*;

#[test]
fn a_baked_renderer_without_the_constructor_registry_fails_the_player_seam() {
    // A build whose render packages registered no feature constructors has a
    // live AcaciaRenderer but no RenderFeatureConstructorRegistry. An empty
    // binary table is a valid, minimal AcaciaRendererConfig, so decoding
    // succeeds and assembly reaches the registry lookup.
    let id = acacia_core::AssetId::from_stable_name("runtime-test-renderer");
    let payload =
        acacia_binary::binary_value::encode(&acacia_binary::Value::Table(acacia_binary::Table::new())).unwrap();
    let player = crate::player_composition::PlayerComposition {
        config: RuntimeConfig {
            renderers: acacia_loader::RendererManifest {
                renderers: vec![acacia_loader::BakedRenderer { id, pipeline: payload }],
                defaults: vec![id],
                quality_levels: Vec::new(),
            },
            ..RuntimeConfig::default()
        },
    };
    let mut app = App::new();
    app.add_resource(acacia_render::AcaciaRenderer::new());

    let error = player
        .apply_renderers(&mut app)
        .expect_err("a build without the constructor registry must fail");
    assert!(
        matches!(
            error,
            PlayerCompositionError::ApplyRenderer(acacia_render::RenderConfigError::MissingConstructorRegistry)
        ),
        "the error must report the missing registry, got {error}"
    );
}

#[cfg(feature = "acacia-video")]
#[test]
fn platform_plugins_install_video_ui_runtime() {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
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
    not(feature = "server"),
    target_os = "macos",
    target_arch = "aarch64"
))]
#[test]
fn macos_offers_videotoolbox_before_software_without_a_graphics_device() {
    use acacia_video::BackendId;

    let config = runtime_config_with_packages(&["acacia-video"]);
    plugins::base::install_video_backends(&App::new(), &config);
    let registry = acacia_video::default_registry().expect("the platform registry is valid");
    assert_eq!(registry.ids(), [BackendId::VideoToolbox, BackendId::Av1Software]);
}

#[cfg(all(
    feature = "acacia-video",
    feature = "acacia-rendering",
    not(feature = "server"),
    any(target_os = "linux", target_os = "windows")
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
    acacia_tracing_test_support::with_subscriber(subscriber, || {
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
    feature = "acacia-ui"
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
    app.add_plugins(acacia_app::MinimalPlugins);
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
