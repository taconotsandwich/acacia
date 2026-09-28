use std::path::Path;

#[cfg(test)]
#[path = "../../../acacia-engine-packages/src/tests/managed/test_fixture.rs"]
mod managed_engine_test_fixture;

use acacia_app::console_plugin::LogReceiverResource;
use acacia_app::{
    App, CollisionSettings, ConsolePlugin, MinimalPlugins, RenderLayerSettings, TagSettings,
};
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_ecs::GlobalTransform3D;
#[cfg(feature = "editor-package-acacia-rendering")]
use acacia_gpu::GpuPlugin;
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_line::LinePlugin;
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_material::UnlitPlugin;
use acacia_node::NodePlugin;
#[cfg(feature = "editor-package-acacia-physics2d")]
use acacia_physics2d_rapier::PhysicsPlugin2D;
#[cfg(feature = "editor-package-acacia-physics3d")]
use acacia_physics3d_rapier::PhysicsPlugin3D;
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    not(feature = "editor-package-acacia-rendering3d")
))]
use acacia_render::RenderCorePlugin;
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_render3d::RenderPlugin3D;
use acacia_script_cs::ScriptingPlugin;
use acacia_scripting_ffi::ffi::debug::init_log_collector;

#[cfg(feature = "editor-package-acacia-input")]
use super::input;
use super::session::ScriptingState;

pub(super) fn build_physics_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    #[cfg(feature = "editor-package-acacia-physics3d")]
    app.add_plugin(PhysicsPlugin3D);
    #[cfg(feature = "editor-package-acacia-physics2d")]
    app.add_plugin(PhysicsPlugin2D);
    #[cfg(feature = "editor-package-acacia-ui")]
    app.add_plugin(acacia_ui::UiPlugin);
    // The physics-only app still loads all project classification settings.
    app.register_settings::<RenderLayerSettings>();
    app.register_settings::<CollisionSettings>();
    app.register_settings::<TagSettings>();
    app
}

// Open a GPU device on the Acacia RHI wgpu backend for the offscreen render
// app. Explicit backend selection (rather than the native linked default) keeps
// the device backend aligned with the wgpu shader library baked into this crate.
#[cfg(feature = "editor-package-acacia-rendering")]
fn create_offscreen_gpu() -> Option<acacia_gpu::GpuDevice> {
    #[cfg(test)]
    return shared_offscreen_gpu::get();
    #[cfg(not(test))]
    open_offscreen_gpu()
}

#[cfg(feature = "editor-package-acacia-rendering")]
fn open_offscreen_gpu() -> Option<acacia_gpu::GpuDevice> {
    let config = acacia_gpu::adapter::graphics_config_from_adapter_env().ok()?;
    let device = acacia_gpu::GpuDevice::new_with_backend_factory(
        None,
        &config,
        "wgpu",
        std::sync::Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )
    .ok()?;
    acacia_gpu::adapter::validate_gpu_adapter(device, config.adapter.software).ok()
}

// `build_render_app` runs once per offscreen test, and a backend device opened
// while another libtest thread is opening or closing one faults the Vulkan
// loader as it walks its device list. Open the wgpu-pinned device once for the
// process and hand out clones, mirroring the master `acacia_gpu::test_helpers`
// keeps for the linked backend. The exit teardown it registers drops this one
// ahead of the driver's own handlers.
#[cfg(all(test, feature = "editor-package-acacia-rendering"))]
mod shared_offscreen_gpu {
    use std::sync::{Mutex, OnceLock};

    static DEVICE: OnceLock<Mutex<Option<acacia_gpu::GpuDevice>>> = OnceLock::new();

    pub(super) fn get() -> Option<acacia_gpu::GpuDevice> {
        let cell = DEVICE.get_or_init(|| {
            let device = super::open_offscreen_gpu();
            if device.is_some() {
                acacia_gpu::test_helpers::register_exit_teardown(release);
            }
            Mutex::new(device)
        });
        // A panicking test leaves the master intact, so read through poison.
        cell.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn release() {
        let Some(cell) = DEVICE.get() else {
            return;
        };
        let taken = cell
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        drop(taken);
    }
}

#[cfg(feature = "editor-package-acacia-rendering")]
pub(super) fn build_render_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    app.add_plugin(RenderPlugin3D);
    #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
    app.add_plugin(RenderCorePlugin);
    // The offscreen render app embeds a wgpu-baked shader library, so its GPU
    // device must run on the Acacia RHI wgpu backend for the baked artifacts to
    // match the linked backend -- the native `GpuPlugin` default is Metal on
    // macOS, which the wgpu library has no artifact for. Mirrors the editor
    // shell's viewport GPU. Absent a device the caller reports "no GPU adapter"
    // and skips gracefully.
    if let Some(gpu) = create_offscreen_gpu() {
        GpuPlugin::insert_device(&mut app, gpu);
    }
    // The material and UI GPU pipelines require a `ShaderVariantCache` (routed
    // through Acacia RHI). Install the asset server and baked shader library
    // before the render plugins so the headless offscreen route renders
    // geometry and UI overlays instead of a bare clear.
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_shader::ShaderPlugin::new(std::sync::Arc::new(
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!(
            "ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH"
        )))
        .expect("editor runtime shader library must be a valid baked artifact"),
    )));
    // The shared post effects build their fullscreen pipelines from their own
    // package, so the offscreen route composites through them with or without
    // the 3D material plugins.
    #[cfg(feature = "editor-package-acacia-post")]
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    app.add_plugin(UnlitPlugin);
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    app.add_plugin(LinePlugin);
    #[cfg(feature = "editor-package-acacia-video")]
    app.add_plugin(acacia_video::VideoPlugin);
    #[cfg(feature = "editor-package-acacia-ui")]
    app.add_plugin(acacia_ui::UiPlugin);
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app
}

pub(super) fn build_scripting_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    install_scripting(&mut app);
    app
}

pub(super) fn install_scripting(app: &mut App) {
    acacia_runtime::retain_managed_pinvoke_exports();
    app.add_plugin(ScriptingPlugin);
    app.add_plugin(ConsolePlugin);
    // The scripting input FFI reads raw device state from an `InputResource`.
    // The backend feeds queued transitions through the production input provider.
    #[cfg(feature = "editor-package-acacia-input")]
    input::install_input_resource(app);
    acacia_runtime::install_pending_script_attach_pass(app);
}

pub(super) fn setup_scripting(
    app: &mut App,
    scripts_dir: &Path,
) -> Result<Option<ScriptingState>, String> {
    check_editor_managed_engine(scripts_dir)?;

    // Capture C# Debug.Log output for the editor console. The collector is
    // process-global, but each play session installs its own receiver.
    let receiver = init_log_collector();
    app.world.insert_resource(LogReceiverResource(receiver));

    match acacia_runtime::setup_managed_play(app, scripts_dir) {
        Ok(true) => Ok(Some(ScriptingState::default())),
        Ok(false) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

// Editor play hosts the project's scripts against the `Acacia.Engine.dll`
// staged next to them, and drives reload through `Acacia.Engine.ReloadBridge` --
// a type only the `-p:AcaciaEditor=true` build compiles in. A stale non-editor
// build otherwise loads fine and fails much later as a raw TypeLoad inside the
// managed bootstrap, so diagnose the flavor here. An absent assembly is left to
// `setup_managed_play`, which distinguishes "no managed code to run" from a
// genuinely missing engine assembly.
fn check_editor_managed_engine(scripts_dir: &Path) -> Result<(), String> {
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");
    if !engine_dll.is_file()
        || acacia_engine_packages::is_editor_managed_engine_assembly(&engine_dll)
    {
        return Ok(());
    }
    Err(format!(
        "{} was found but is not an editor build of Acacia.Engine \
         (Acacia.Engine.ReloadBridge is missing); rebuild it with -p:AcaciaEditor=true",
        engine_dll.display()
    ))
}

#[cfg(test)]
#[path = "../tests/full/app_stack/mod.rs"]
mod tests;
