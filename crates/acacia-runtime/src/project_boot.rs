use acacia_app::App;

#[cfg(feature = "acacia-storage")]
use crate::persistence::configure_persistence;
#[cfg(feature = "acacia-render")]
use crate::world_boot::apply_project_renderer_merge;
use crate::{
    asset_data::{discover_data_dir, mount_asset_data},
    managed_scripts::{load_managed_scripts, load_native_plugins, register_static_native_plugins},
    pending_scripts::attach_pending_managed_scripts,
    world_boot::{ensure_visible_world, load_startup_node},
    RuntimeConfig,
};

pub(crate) fn boot_project(app: &mut App) {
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

    #[cfg(feature = "acacia-storage")]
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
    load_managed_scripts(app, &data_dir);
    // Load native C-ABI plugin dylibs after the scripting host wired the
    // `PluginLibraryNotifier`, so each load notifies the C# DllImport resolver.
    load_native_plugins(app, &data_dir, &config.native_plugins);
    // RELEASE static linking: plugins force-linked into the host executable
    // have no dylib to load -- register them with the C# resolver under the
    // `@main` sentinel so `[DllImport("plugin")]` resolves to this process.
    register_static_native_plugins(app, &config.static_native_plugins);
    // Pre-populate DataBridge with every .acaciadata before scripts run so
    // Assets.Load<T : AcaciaData> from inside Update short-circuits at
    // DataBridge.GetCached and avoids the nested-FFI world-borrow path.
    // Ordering: must run after load_managed_scripts (DataBridge needs its
    // RegisterDataType calls) and before load_startup_node / script attach.
    acacia_scripting::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None);
    // Cache C#-consumed project settings into the managed DataBridge under their
    // `settings://<stem>` stable ids. Native providers were already applied as
    // resources by `load_all_settings`; this mirror feeds `ProjectSettings.Get<T>()`.
    // Must run before the renderer merge below, which resolves the project's
    // configured renderer through that managed lookup.
    acacia_scripting::ffi::data_asset::pre_cache_project_settings(&mut app.world, &data_dir);
    // Additive startup merge: layer the project's authored camera renderer asset
    // onto the plugin-assembled pipeline. Runs after the asset cache is
    // populated (so the renderer + feature assets resolve out of
    // `DataBridge.GetCached`) and before the startup node / first frame. A
    // clean no-op when no renderer is configured for the active camera source;
    // a loud, fatal-looking error on mismatch/unknown feature.
    //
    // Only invoked when this binary has a renderer at all. Headless/server
    // builds compile the render feature -- and with it the
    // `acacia_render_pipeline_*` FFI exports -- out of the host entirely, so
    // the managed apply entry would throw EntryPointNotFoundException at its
    // first native call. There is no pipeline to merge onto; skipping is the
    // clean no-op the merge already promises for renderer-less runs.
    #[cfg(feature = "acacia-render")]
    apply_project_renderer_merge(&mut app.world, &config);
    load_startup_node(app, &data_dir, &config);
    attach_pending_managed_scripts(&mut app.world);
    // Node assets spawned at runtime carry the same PendingScriptFields the
    // boot pass above drains; drain again at end of frame so their authored
    // scripts attach. PostRender runs after every script dispatch phase, so a
    // spawn from any lifecycle callback is picked up the same frame.
    app.add_exclusive_system(
        acacia_ecs::Phase::PostRender,
        attach_pending_managed_scripts,
    );
    ensure_visible_world(app);
}
