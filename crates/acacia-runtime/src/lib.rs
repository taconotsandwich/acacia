use acacia_app::App;
#[cfg(not(feature = "server"))]
use acacia_app::DefaultPlugins;
#[cfg(all(
    test,
    any(
        feature = "acacia-render2d",
        feature = "acacia-render3d",
        feature = "acacia-video"
    )
))]
use acacia_app::MinimalPlugins;
#[cfg(feature = "server")]
use acacia_app::ServerPlugins;
use acacia_ecs::Resource;

// Generated FFI-export retention: defines `retain_generated_ffi_exports()`,
// which references every API-described `#[no_mangle]` export so the linker
// keeps it available for managed P/Invoke resolution. Regenerate with
// acacia-bindgen (see emit_rust_ffi_retain).
include!("../../../bindings/output/ffi_retain.rs");

mod asset_data;
mod config;
mod coreclr_host;
mod error;
mod ffi_exports;
mod logging;
#[cfg(not(target_arch = "wasm32"))]
mod managed_scripts;
mod pending_scripts;
#[cfg(feature = "acacia-storage")]
mod persistence;
mod plugins;
#[cfg(not(target_arch = "wasm32"))]
mod project_boot;
#[cfg(any(
    test,
    all(
        target_arch = "wasm32",
        feature = "acacia-render",
        feature = "internal-window",
        not(feature = "server")
    )
))]
mod web_settings;
mod project_time;
// The web boot entry needs a canvas-backed GPU device (`acacia-render`, the
// feature shared by both `acacia-render2d` and `acacia-render3d`) and a
// browser window/winit surface (`internal-window`) to assemble; those are
// the features that provide `acacia_gpu`, `acacia_render`, `acacia_window`
// and `acacia_winit`, all referenced unconditionally inside `web.rs`. The
// render2d-only pipeline calls inside `web.rs` are separately cfg-gated so a
// render3d (no render2d) web build -- e.g. the stock scaffold project --
// still gets a boot entry. A featureless wasm build legitimately has no web
// boot entry at all.
#[cfg(all(
    target_arch = "wasm32",
    feature = "acacia-render",
    feature = "internal-window",
    not(feature = "server")
))]
mod web;
mod world_boot;

#[cfg(not(target_arch = "wasm32"))]
use asset_data::discover_data_dir;
pub(crate) use config::RuntimeConfig;
#[cfg(not(target_arch = "wasm32"))]
pub use coreclr_host::{shared_coreclr_engine_bridge_dll, shared_coreclr_host};
pub(crate) use error::RuntimeError;
pub use ffi_exports::retain_managed_pinvoke_exports;
pub use logging::init_logging;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StartupFailure {
    errors: Vec<String>,
}

impl StartupFailure {
    pub fn new(error: impl Into<String>) -> Self {
        Self {
            errors: vec![error.into()],
        }
    }

    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    pub fn summary(&self) -> String {
        self.errors.join("; ")
    }

    #[cfg_attr(not(feature = "server"), allow(dead_code))]
    pub(crate) fn record(app: &mut App, error: impl Into<String>) {
        let error = error.into();
        tracing::error!("{error}");
        if app.world.get_resource::<Self>().is_none() {
            app.world.insert_resource(Self::default());
        }
        app.world.resource_mut::<Self>().errors.push(error);
    }
}

impl Resource for StartupFailure {}
#[cfg(not(target_arch = "wasm32"))]
pub use managed_scripts::{
    abort_managed_play, managed_play_is_loaded, reload_managed_play, setup_managed_play,
    teardown_managed_play, ManagedPlayScriptReloadMode, ManagedPlayScriptReloadReport,
};
#[cfg(all(
    target_arch = "wasm32",
    feature = "acacia-render",
    feature = "internal-window",
    not(feature = "server")
))]
pub use web::{acacia_runtime_run_web, acacia_web_bridge_alloc, acacia_web_bridge_free};

struct PendingManagedScriptAttachPass;

pub fn install_pending_managed_script_attach_pass(app: &mut App) {
    if app
        .schedule
        .insert_marker::<PendingManagedScriptAttachPass>()
    {
        app.add_exclusive_system(
            acacia_ecs::Phase::PostRender,
            pending_scripts::attach_pending_managed_scripts,
        );
    }
}

pub fn build_app() -> App {
    retain_managed_pinvoke_exports();
    let mut app = App::new();
    #[cfg(not(feature = "server"))]
    app.add_plugins(DefaultPlugins);
    #[cfg(feature = "server")]
    app.add_plugins(ServerPlugins);
    #[cfg(feature = "server")]
    world_boot::install_server_node_load_policy(&mut app);
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Resolve packages before assembling render plugins so a 2D-only
        // project can skip the 3D material pipelines entirely.
        // Those pipelines bind up to 6 descriptor sets, exceeding the
        // `maxBoundDescriptorSets` minimum of 4 that mobile Vulkan -- and the
        // Android emulator's SwiftShader device -- enforce. Mirrors the 2D-only
        // branch of `build_web_app`.
        let config = discover_data_dir()
            .map(|dir| RuntimeConfig::load(&dir).unwrap_or_default())
            .unwrap_or_default();
        plugins::add_platform_plugins_for_config(&mut app, &config);
        project_boot::boot_project(&mut app);
    }
    #[cfg(target_arch = "wasm32")]
    add_platform_plugins(&mut app);
    app
}

#[cfg(target_arch = "wasm32")]
fn add_platform_plugins(app: &mut App) {
    let config = RuntimeConfig::default_3d();
    plugins::add_platform_plugins_for_config(app, &config);
}

#[cfg(all(not(target_arch = "wasm32"), feature = "internal-window"))]
pub fn run_native() -> Result<(), acacia_winit::WinitError> {
    init_logging();
    acacia_winit::run_winit(build_app())
}

#[no_mangle]
#[cfg(not(target_arch = "wasm32"))]
pub extern "C" fn acacia_runtime_entry() {
    init_logging();
    let mut app = build_app();
    app.run_once();
}

#[cfg(all(
    not(target_os = "android"),
    not(target_arch = "wasm32"),
    feature = "internal-window"
))]
#[no_mangle]
pub extern "C" fn acacia_runtime_run_native() {
    init_logging();
    if let Err(err) = acacia_winit::run_winit(build_app()) {
        tracing::error!("acacia runtime failed: {err}");
    }
}

#[cfg(all(target_os = "android", feature = "internal-window"))]
#[no_mangle]
fn android_main(android_app: acacia_winit::AndroidApp) {
    init_logging();
    // Extract APK-bundled assets to internal storage and point
    // `ACACIA_DATA_DIR` at them before `build_app()` boots the project, since
    // boot reads asset data and managed scripts from that directory.
    acacia_winit::prepare_android_assets(&android_app);
    if let Err(err) = acacia_winit::run_android(build_app(), android_app) {
        tracing::error!("acacia runtime failed: {err}");
    }
}

#[cfg(test)]
mod tests;
