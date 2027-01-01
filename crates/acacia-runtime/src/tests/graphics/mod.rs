use std::sync::Mutex;

use tracing_subscriber::layer::SubscriberExt;

use super::*;

#[test]
fn graphics_install_makes_baked_shaders_available_before_device_creation() {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    let config = RuntimeConfig::default();

    install(&mut app, &config).expect("install the linked backend's baked shaders");

    assert_eq!(
        *app.world.resource::<acacia_gpu::GraphicsConfig>(),
        config.graphics.to_gpu_config()
    );
    assert!(app.world.get_resource::<acacia_gpu::GpuDevice>().is_none());
    let shaders = app.world.resource::<acacia_shader::ShaderVariantCache>();
    let baked = acacia_shader::ShaderLibrary::decode(include_bytes!(env!("ACACIA_SHADER_LIBRARY_PATH"))).unwrap();
    assert_eq!(shaders.library().len(), baked.len());
    for (key, package) in baked.iter() {
        let installed = shaders.library().package(key).unwrap();
        assert_eq!(installed.artifacts(), package.artifacts());
    }
}

#[test]
fn the_graphics_backend_env_names_the_device_backend() {
    let config = RuntimeConfig::default();
    let manifest = config.graphics.to_gpu_config();
    assert_eq!(gpu_config(&config, None).unwrap(), manifest);
    for (value, backend) in [
        ("native", acacia_core::GraphicsBackendPreference::Native),
        ("wgpu", acacia_core::GraphicsBackendPreference::Wgpu),
    ] {
        assert_eq!(
            gpu_config(&config, Some(OsStr::new(value))).unwrap(),
            acacia_gpu::GraphicsConfig {
                backend,
                ..manifest.clone()
            }
        );
    }
}

#[test]
fn other_graphics_backend_env_values_are_rejected() {
    let config = RuntimeConfig::default();
    for value in ["", "Native", "metal", "vulkan"] {
        assert_eq!(
            gpu_config(&config, Some(OsStr::new(value))).unwrap_err(),
            format!("ACACIA_GRAPHICS_BACKEND must be 'native' or 'wgpu', found {value:?}")
        );
    }
}

fn library(backends: &[acacia_rhi::BackendId]) -> acacia_shader::ShaderLibrary {
    let artifacts = backends
        .iter()
        .map(|&backend| acacia_rhi::ShaderDescriptor {
            label: None,
            package_digest: [1; 32],
            artifact_digest: [2; 32],
            interface_digest: [3; 32],
            artifact: acacia_rhi::ShaderArtifact {
                backend,
                format: acacia_rhi::ArtifactFormatId::WGPU_WGSL,
                payload: Arc::from(*b"shader"),
                backend_abi: Arc::from([]),
            },
        })
        .collect();
    let package = acacia_gpu::ShaderArtifactPackage::new(
        artifacts,
        vec![acacia_gpu::ShaderEntryPoint {
            stage: acacia_rhi::ShaderStage::Vertex,
            name: "vs_main".to_string(),
            id: acacia_rhi::ShaderEntryPointId::new(1, 1).unwrap(),
        }],
        Vec::new(),
    )
    .unwrap();
    acacia_shader::ShaderLibrary::from_packages([(
        acacia_shader::VariantKey::new("sprite", Default::default()),
        package,
    )])
    .unwrap()
}

#[test]
fn baked_shaders_must_hold_the_active_backend_among_any_others() {
    use acacia_rhi::BackendId;
    let metal = acacia_gpu::LinkedBackend {
        id: BackendId::METAL,
        name: "metal".to_string(),
    };
    let wgpu = acacia_gpu::LinkedBackend {
        id: BackendId::WGPU,
        name: "wgpu".to_string(),
    };

    let both = library(&[BackendId::METAL, BackendId::WGPU]);
    assert_eq!(validate_library_backend(&both, &metal), Ok(()));
    assert_eq!(validate_library_backend(&both, &wgpu), Ok(()));
    assert_eq!(
        validate_library_backend(&library(&[BackendId::METAL]), &wgpu),
        Err(format!(
            "baked shader 'sprite' variant {{}} has no wgpu artifact, found backend ids [{}]",
            BackendId::METAL.value()
        ))
    );
}

/// Records the message of every INFO event.
#[derive(Clone, Default)]
struct InfoLines(Arc<Mutex<Vec<String>>>);

#[derive(Default)]
struct Message(String);

impl tracing::field::Visit for Message {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for InfoLines {
    fn on_event(&self, event: &tracing::Event<'_>, _context: tracing_subscriber::layer::Context<'_, S>) {
        if *event.metadata().level() == tracing::Level::INFO {
            let mut message = Message::default();
            event.record(&mut message);
            self.0.lock().unwrap().push(message.0);
        }
    }
}

/// The INFO lines `action` logs.
fn info_lines(action: impl FnOnce()) -> Vec<String> {
    let lines = InfoLines::default();
    acacia_tracing_test_support::with_subscriber(tracing_subscriber::registry().with(lines.clone()), action);
    lines.0.lock().unwrap().clone()
}

#[test]
fn startup_logs_the_kind_of_backend_the_device_runs_on() {
    for (id, name, wgpu_api, line) in [
        (
            acacia_rhi::BackendId::METAL,
            "metal",
            None,
            "graphics backend: native Metal",
        ),
        (
            acacia_rhi::BackendId::VULKAN,
            "ash",
            None,
            "graphics backend: native Vulkan",
        ),
        (
            acacia_rhi::BackendId::WGPU,
            "wgpu",
            Some("Vulkan"),
            "graphics backend: wgpu on Vulkan",
        ),
    ] {
        let backend = acacia_gpu::LinkedBackend {
            id,
            name: name.to_owned(),
        };
        assert_eq!(info_lines(|| log_backend(&backend, wgpu_api)), [line]);
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn install_without_device_drains_dropped_textures_and_compute_objects() {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    let config = RuntimeConfig {
        engine_packages: vec!["acacia-rendering".to_owned(), "acacia-compute".to_owned()],
        ..RuntimeConfig::default()
    };

    install_without_device(&mut app, &config);

    let rt = {
        let mut reg = app.world.resource_mut::<acacia_gpu::RuntimeTextureRegistry>();
        let limits = reg.limits().clone();
        reg.create(4, 4, acacia_gpu::TextureFormat::Rgba8Unorm, &limits)
            .unwrap()
    };
    let target = app
        .world
        .resource_mut::<acacia_gpu::RuntimeRenderTextureRegistry>()
        .create(4, 4, acacia_gpu::TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    assert_eq!(
        acacia_gpu::RuntimeTextureRegistry::queue_finalized(rt),
        acacia_gpu::FinalizeOutcome::Queued
    );
    assert_eq!(
        acacia_gpu::RuntimeRenderTextureRegistry::queue_finalized(target),
        acacia_gpu::FinalizeOutcome::Queued
    );

    #[cfg(feature = "acacia-compute")]
    let (buf, rb) = {
        let buf = app
            .world
            .resource_mut::<acacia_gpu::ComputeBufferRegistry>()
            .create(2, 4, acacia_gpu::ComputeBufferType::Default)
            .unwrap();
        let rb = app
            .world
            .resource_mut::<acacia_gpu::ReadbackRegistry>()
            .request_pending();
        assert_eq!(
            acacia_gpu::ComputeBufferRegistry::queue_finalized(buf),
            acacia_gpu::FinalizeOutcome::Queued
        );
        assert_eq!(
            acacia_gpu::ReadbackRegistry::queue_finalized(rb),
            acacia_gpu::FinalizeOutcome::Queued
        );
        (buf, rb)
    };

    app.update();

    assert!(
        app.world
            .resource::<acacia_gpu::RuntimeTextureRegistry>()
            .get(rt)
            .is_none()
    );
    assert!(
        app.world
            .resource::<acacia_gpu::RuntimeRenderTextureRegistry>()
            .get(target)
            .is_none()
    );
    #[cfg(feature = "acacia-compute")]
    {
        assert!(
            app.world
                .resource::<acacia_gpu::ComputeBufferRegistry>()
                .get(buf)
                .is_none()
        );
        assert!(
            app.world
                .resource::<acacia_gpu::ReadbackRegistry>()
                .status(rb)
                .is_none()
        );
    }
}
