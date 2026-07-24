use std::path::Path;

use acacia_app::console_plugin::LogReceiverResource;
use acacia_app::{App, ConsolePlugin, LayerSettings, MinimalPlugins};
#[cfg(feature = "editor-package-acacia-render3d")]
use acacia_ecs::GlobalTransform3D;
#[cfg(feature = "editor-package-acacia-render")]
use acacia_gpu::GpuPlugin;
#[cfg(feature = "editor-package-acacia-render3d")]
use acacia_line::LinePlugin;
#[cfg(feature = "editor-package-acacia-render3d")]
use acacia_material::UnlitPlugin;
use acacia_node::NodePlugin;
#[cfg(feature = "editor-package-acacia-physics2d")]
use acacia_physics2d_rapier::Physics2DPlugin;
#[cfg(feature = "editor-package-acacia-physics3d")]
use acacia_physics3d_rapier::Physics3DPlugin;
#[cfg(feature = "editor-package-acacia-render3d")]
use acacia_render::Render3DPlugin;
#[cfg(all(
    feature = "editor-package-acacia-render",
    not(feature = "editor-package-acacia-render3d")
))]
use acacia_render::RenderCorePlugin;
use acacia_script_cs::ScriptingPlugin;
use acacia_scripting_ffi::ffi::debug::init_log_collector;

#[cfg(feature = "editor-package-acacia-input")]
use super::input;
use super::session::ScriptingState;

pub(super) fn build_physics_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    #[cfg(feature = "editor-package-acacia-physics3d")]
    app.add_plugin(Physics3DPlugin);
    #[cfg(feature = "editor-package-acacia-physics2d")]
    app.add_plugin(Physics2DPlugin);
    #[cfg(feature = "editor-package-acacia-ui")]
    app.add_plugin(acacia_ui::UiPlugin);
    // Register the VideoPlayer component/descriptor so a non-scripted world
    // carrying one is not dropped during canonicalization. This physics-only
    // backend has no render stack, so `video_world_system` early-returns (no
    // TextureStore/MaterialStore) -- the component round-trips but does not
    // decode here.
    #[cfg(feature = "editor-package-acacia-video")]
    app.add_plugin(acacia_video::VideoPlugin);
    // Register the layers provider so a later `load_all_settings` applies the
    // project's authored layer names and collision matrices to this world.
    app.register_settings::<LayerSettings>();
    app
}

// Open a GPU device on the Acacia RHI wgpu backend for the offscreen render
// app. Explicit backend selection (rather than the native linked default) keeps
// the device backend aligned with the wgpu shader library baked into this crate.
#[cfg(feature = "editor-package-acacia-render")]
fn create_offscreen_gpu() -> Option<acacia_gpu::GpuDevice> {
    acacia_gpu::GpuDevice::new_with_backend_factory(
        None,
        &acacia_gpu::GraphicsConfig::default(),
        "wgpu",
        std::sync::Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )
    .ok()
}

#[cfg(feature = "editor-package-acacia-render")]
pub(super) fn build_render_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    #[cfg(feature = "editor-package-acacia-render3d")]
    app.add_plugin(Render3DPlugin);
    #[cfg(not(feature = "editor-package-acacia-render3d"))]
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
    #[cfg(feature = "editor-package-acacia-render3d")]
    app.add_plugin(UnlitPlugin);
    #[cfg(feature = "editor-package-acacia-render3d")]
    app.add_plugin(LinePlugin);
    #[cfg(feature = "editor-package-acacia-video")]
    app.add_plugin(acacia_video::VideoPlugin);
    #[cfg(feature = "editor-package-acacia-ui")]
    app.add_plugin(acacia_ui::UiPlugin);
    #[cfg(feature = "editor-package-acacia-render3d")]
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app
}

pub(super) fn build_scripting_app() -> App {
    acacia_runtime::retain_managed_pinvoke_exports();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(ScriptingPlugin);
    app.add_plugin(ConsolePlugin);
    // The scripting input FFI reads raw device state from an `InputResource`.
    // The backend drives `raw_state` directly so injected edges survive a frame.
    #[cfg(feature = "editor-package-acacia-input")]
    input::install_input_resource(&mut app);
    acacia_runtime::install_pending_script_attach_pass(&mut app);
    app
}

pub(super) fn setup_scripting(
    app: &mut App,
    scripts_dir: &Path,
) -> Result<Option<ScriptingState>, String> {
    // Capture C# Debug.Log output for the editor console. The collector is
    // process-global, but each play session installs its own receiver.
    let receiver = init_log_collector();
    app.world.insert_resource(LogReceiverResource(receiver));

    match acacia_runtime::setup_managed_play(app, scripts_dir) {
        Ok(true) => Ok(Some(ScriptingState { last_log_id: 0 })),
        Ok(false) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}
