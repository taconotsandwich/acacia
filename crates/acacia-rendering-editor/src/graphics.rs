use std::path::Path;

use acacia_app::App;
use acacia_editor_play::PlayError;
use acacia_editor_runtime::presenter::PlayAdapter;
use acacia_gpu::GpuPlugin;
use acacia_project::manifest::{
    GraphicsDevicePreference, GraphicsSoftwareAdapterPolicy, ManifestError, ProjectManifest,
};
use acacia_runtime::PlayerGraphics;

/// The project's graphics settings, on `adapter`.
pub(crate) fn graphics_config(
    project_root: &Path,
    adapter: PlayAdapter,
) -> Result<acacia_gpu::GraphicsConfig, PlayError> {
    let graphics = match ProjectManifest::load(project_root) {
        Ok(manifest) => manifest.graphics,
        Err(ManifestError::NotFound(_)) => ProjectManifest::default().graphics,
        Err(error) => {
            return Err(PlayError::backend(format!(
                "failed to load project manifest for graphics: {error}"
            )));
        }
    };
    let mut config = acacia_gpu::GraphicsConfig {
        adapter: acacia_gpu::AdapterSelection {
            preference: match graphics.device_preference {
                GraphicsDevicePreference::Auto => acacia_gpu::DevicePreference::Auto,
                GraphicsDevicePreference::Performance => acacia_gpu::DevicePreference::Performance,
                GraphicsDevicePreference::Efficiency => acacia_gpu::DevicePreference::Efficiency,
            },
            software: software_adapter_policy(graphics.software_adapter),
        },
        ..acacia_gpu::GraphicsConfig::default()
    };
    match adapter {
        PlayAdapter::Project => {}
        PlayAdapter::Editor => {
            if let Some(backend) =
                acacia_runtime::graphics_backend_override().map_err(PlayError::backend)?
            {
                config.backend = backend;
            }
        }
        PlayAdapter::Hardware => {
            config.adapter.software = acacia_gpu::SoftwareAdapterPolicy::Forbid
        }
        PlayAdapter::Software => {
            config.adapter.software = acacia_gpu::SoftwareAdapterPolicy::Require;
        }
    }
    Ok(config)
}

fn software_adapter_policy(
    authored: GraphicsSoftwareAdapterPolicy,
) -> acacia_gpu::SoftwareAdapterPolicy {
    match authored {
        GraphicsSoftwareAdapterPolicy::Require => acacia_gpu::SoftwareAdapterPolicy::Require,
        GraphicsSoftwareAdapterPolicy::Forbid => unrequired_software_adapter_policy(),
    }
}

fn unrequired_software_adapter_policy() -> acacia_gpu::SoftwareAdapterPolicy {
    #[cfg(feature = "test-support")]
    {
        acacia_gpu::test_helpers::gpu_test_adapter_policy()
    }
    #[cfg(not(feature = "test-support"))]
    {
        acacia_gpu::SoftwareAdapterPolicy::Forbid
    }
}

/// Open a device on `adapter` in `app`, which runs the minimal plugins,
/// keeping one it already holds, and the graphics the player's assembly draws
/// with on it.
pub(crate) fn install_play_device(
    app: &mut App,
    project_root: &Path,
    adapter: PlayAdapter,
) -> Result<PlayerGraphics, PlayError> {
    if app
        .world
        .get_resource::<acacia_gpu::GraphicsConfig>()
        .is_none()
    {
        app.add_resource(graphics_config(project_root, adapter)?);
    }
    // Without this every play-mode test opens its own backend device, and
    // this suite runs with libtest at its default width, so on a many-core
    // host dozens of device create and destroy pairs overlap and fault the
    // Vulkan loader while it walks its device list. The shared master opens
    // once per process and already carries the exit teardown that drops it
    // ahead of the driver's own atexit handlers. A manifest demanding the
    // software rasterizer keeps the selection installed above instead,
    // because the master is opened from `ACACIA_GPU_TEST_ADAPTER`. Keep a
    // device already owned by the offscreen app: replacing its stores here
    // invalidates the material pipelines and buffers created with that device.
    #[cfg(any(test, feature = "test-support"))]
    if app.world.get_resource::<acacia_gpu::GpuDevice>().is_none()
        && *app.world.resource::<acacia_gpu::GraphicsConfig>()
            == acacia_gpu::test_helpers::gpu_test_graphics_config()
        && let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu()
    {
        // Sharing a test device keeps the host's asynchronous pipeline policy
        // outside this crate's unit tests.
        GpuPlugin::insert_device(app, gpu.with_pipeline_waiting(cfg!(test)));
    }
    GpuPlugin::try_build(app).map_err(|err| {
        PlayError::backend(format!("failed to initialize play-mode graphics: {err}"))
    })?;
    Ok(PlayerGraphics::Device {
        device: app.world.resource::<acacia_gpu::GpuDevice>().clone(),
        shaders: acacia_editor_shaders::editor_shader_library(),
    })
}
