use acacia_app::{App, MinimalPlugins};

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
mod persistence;
mod plugins;
#[cfg(target_arch = "wasm32")]
mod web;
mod world_boot;

#[cfg(test)]
use asset_data::data_dir_candidates;
#[cfg(not(target_arch = "wasm32"))]
use asset_data::{discover_data_dir, mount_asset_data};
pub(crate) use config::RuntimeConfig;
#[cfg(test)]
use coreclr_host::resolve_engine_bridge_dll;
#[cfg(not(target_arch = "wasm32"))]
pub use coreclr_host::{shared_coreclr_engine_bridge_dll, shared_coreclr_host};
pub(crate) use error::RuntimeError;
pub use ffi_exports::retain_managed_pinvoke_exports;
pub use logging::init_logging;
#[cfg(not(target_arch = "wasm32"))]
use managed_scripts::{load_managed_scripts, load_native_plugins, register_static_native_plugins};
#[cfg(not(target_arch = "wasm32"))]
pub use managed_scripts::{
    reload_managed_play, setup_managed_play, teardown_managed_play, ManagedPlayScriptReloadMode,
    ManagedPlayScriptReloadReport,
};
#[cfg(any(not(target_arch = "wasm32"), test))]
use pending_scripts::attach_pending_managed_scripts;
#[cfg(test)]
use pending_scripts::attach_pending_managed_scripts_report;
#[cfg(test)]
use pending_scripts::script_type_id_from_name;
#[cfg(not(target_arch = "wasm32"))]
use persistence::configure_persistence;
#[cfg(test)]
use persistence::persistence_protection_from_config;
#[cfg(target_arch = "wasm32")]
pub use web::{acacia_runtime_run_web, acacia_web_bridge_alloc, acacia_web_bridge_free};
#[cfg(any(not(target_arch = "wasm32"), test))]
use world_boot::ensure_visible_world;
#[cfg(not(target_arch = "wasm32"))]
use world_boot::{apply_project_renderer_merge, load_startup_node};

pub fn build_app() -> App {
    retain_managed_pinvoke_exports();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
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
        boot_project(&mut app);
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

#[cfg(not(target_arch = "wasm32"))]
fn boot_project(app: &mut App) {
    let Some(data_dir) = discover_data_dir() else {
        tracing::info!("acacia runtime data directory not found; starting default world");
        ensure_visible_world(app);
        return;
    };

    let config = match RuntimeConfig::load(&data_dir) {
        Ok(config) => config,
        Err(err) => {
            tracing::warn!(
                "failed to load runtime metadata from {}: {err}",
                data_dir.display()
            );
            RuntimeConfig::default()
        }
    };
    if !config.project_name.is_empty() {
        tracing::info!("starting Acacia project '{}'", config.project_name);
        #[cfg(feature = "internal-window")]
        if let Some(window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
            window.title = config.project_name.clone();
        }
    }

    configure_persistence(app, &config);
    mount_asset_data(app, &data_dir);
    // Apply project settings (e.g. the InputSettings action map) from
    // `<data_dir>/ProjectSettings/*.acaciadata`. The CLI stages this directory
    // under `data/` so the action-map lookups (`Input.ResolveAction`) used by
    // gameplay scripts resolve against the project's authored bindings instead
    // of defaults. `load_all_settings` scans `<project_path>/ProjectSettings/`,
    // so the directory that *contains* `ProjectSettings/` is `data_dir`.
    acacia_app::load_all_settings(&mut app.world, &data_dir);
    #[cfg(feature = "acacia-audio")]
    if app
        .world
        .get_resource::<acacia_audio::AudioConfig>()
        .is_some()
    {
        acacia_audio::refresh_audio_mixer_state(&mut app.world);
    }
    #[cfg(not(target_arch = "wasm32"))]
    load_managed_scripts(app, &data_dir);
    // Load native C-ABI plugin dylibs after the scripting host wired the
    // `PluginLibraryNotifier`, so each load notifies the C# DllImport resolver.
    #[cfg(not(target_arch = "wasm32"))]
    load_native_plugins(app, &data_dir, &config.native_plugins);
    // RELEASE static linking: plugins force-linked into the host executable
    // have no dylib to load -- register them with the C# resolver under the
    // `@main` sentinel so `[DllImport("plugin")]` resolves to this process.
    #[cfg(not(target_arch = "wasm32"))]
    register_static_native_plugins(app, &config.static_native_plugins);
    // Pre-populate DataBridge with every .acaciadata before scripts run so
    // Assets.Load<T : AcaciaData> from inside Update short-circuits at
    // DataBridge.GetCached and avoids the nested-FFI world-borrow path.
    // Ordering: must run after load_managed_scripts (DataBridge needs its
    // RegisterDataType calls) and before load_startup_node / script attach.
    #[cfg(not(target_arch = "wasm32"))]
    acacia_scripting::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None);
    // Cache C#-consumed project settings (e.g. the render pipeline asset) into the
    // managed DataBridge under their `settings://<stem>` stable ids. Native settings
    // were already applied as resources by `load_all_settings`, but settings with no
    // native provider are not in the asset catalog and would otherwise never reach
    // `ProjectSettings.Get<T>()`. Must run before the renderer merge below, which
    // resolves the project's configured renderer through that managed lookup.
    #[cfg(not(target_arch = "wasm32"))]
    acacia_scripting::ffi::data_asset::pre_cache_project_settings(&mut app.world, &data_dir);
    // Additive startup merge: layer the project's authored 3D renderer asset
    // onto the plugin-assembled pipeline. Runs after the asset cache is
    // populated (so the renderer + feature assets resolve out of
    // `DataBridge.GetCached`) and before the startup node / first frame. A
    // clean no-op when no renderer is configured; a loud, fatal-looking error
    // on mismatch/unknown feature.
    #[cfg(not(target_arch = "wasm32"))]
    apply_project_renderer_merge(&mut app.world, &config);
    load_startup_node(app, &data_dir, &config);
    #[cfg(not(target_arch = "wasm32"))]
    attach_pending_managed_scripts(&mut app.world);
    // Node assets spawned at runtime carry the same PendingScriptFields the
    // boot pass above drains; drain again at end of frame so their authored
    // scripts attach. PostRender runs after every script dispatch phase, so a
    // spawn from any lifecycle callback is picked up the same frame.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_exclusive_system(
        acacia_ecs::Phase::PostRender,
        attach_pending_managed_scripts,
    );
    ensure_visible_world(app);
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
