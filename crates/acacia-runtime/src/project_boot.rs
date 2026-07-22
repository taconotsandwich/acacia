use acacia_app::App;

#[cfg(feature = "scripting")]
use crate::install_pending_managed_script_attach_pass;
#[cfg(feature = "scripting")]
use crate::managed_scripts::load_managed_scripts;
#[cfg(feature = "scripting")]
use crate::pending_scripts::attach_pending_managed_scripts_report;
#[cfg(feature = "acacia-storage")]
use crate::persistence::configure_persistence;
#[cfg(feature = "acacia-render")]
use crate::world_boot::apply_project_renderer_merge;
use crate::StartupFailure;
use crate::{
    asset_data::{discover_data_dir, mount_asset_data},
    managed_scripts::{load_native_plugins, register_static_native_plugins},
    project_time::configure_fixed_timestep,
    world_boot::{ensure_visible_world, load_startup_node},
    RuntimeConfig,
};

pub(crate) fn boot_project(app: &mut App) {
    let Some(data_dir) = discover_data_dir() else {
        #[cfg(feature = "server")]
        StartupFailure::record(app, "runtime data directory not found");
        #[cfg(not(feature = "server"))]
        {
            tracing::info!("acacia runtime data directory not found; starting default world");
            ensure_visible_world(app);
        }
        return;
    };

    boot_project_from_data_dir(app, &data_dir);
}

fn boot_project_from_data_dir(app: &mut App, data_dir: &std::path::Path) {
    #[cfg(feature = "server")]
    if let Err(error) = validate_server_data_dir(data_dir) {
        StartupFailure::record(app, error);
        return;
    }

    let config = match RuntimeConfig::load(data_dir) {
        Ok(config) => config,
        Err(err) => {
            let message = format!(
                "failed to load runtime metadata from {}: {err}",
                data_dir.display()
            );
            if handle_startup_error(app, message) {
                return;
            }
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
    if let Err(err) = configure_persistence(app, &config) {
        if handle_startup_error(app, err) {
            return;
        }
    }
    if let Err(err) = mount_asset_data(app, data_dir) {
        if handle_startup_error(app, format!("failed to mount runtime asset data: {err}")) {
            return;
        }
    }
    // Apply project settings (e.g. the InputSettings action map) from
    // `<data_dir>/settings/project/*.acaciadata`. The CLI stages this directory
    // under `data/` so the action-map lookups (`Input.ResolveAction`) used by
    // gameplay scripts resolve against the project's authored bindings instead
    // of defaults. `load_all_settings` scans `<project_path>/settings/project/`,
    // so the directory that *contains* `settings/project/` is `data_dir`.
    let settings_report = acacia_app::load_all_settings(&mut app.world, data_dir);
    #[cfg(feature = "server")]
    if !settings_report.is_success() {
        StartupFailure::record(
            app,
            format!(
                "failed to load project settings: {}",
                settings_report.summary()
            ),
        );
        return;
    }
    #[cfg(not(feature = "server"))]
    let _ = settings_report;
    if let Err(err) = configure_fixed_timestep(app, &config) {
        if handle_startup_error(app, err) {
            return;
        }
    }
    #[cfg(feature = "acacia-audio")]
    if app
        .world
        .get_resource::<acacia_audio::AudioConfig>()
        .is_some()
    {
        acacia_audio::refresh_audio_mixer_state(&mut app.world);
    }
    #[cfg(feature = "scripting")]
    {
        if let Err(err) = load_managed_scripts(app, data_dir) {
            StartupFailure::record(app, format!("failed to load managed scripts: {err}"));
            return;
        }
    }
    // Load native C-ABI plugin dylibs after managed-host setup when enabled, so
    // each load can notify the installed C# DllImport resolver.
    if let Err(err) = load_native_plugins(app, data_dir, &config.native_plugins) {
        if handle_startup_error(app, err) {
            return;
        }
    }
    // RELEASE static linking: plugins force-linked into the host executable
    // have no dylib to load -- register them with the C# resolver under the
    // `@main` sentinel so `[DllImport("plugin")]` resolves to this process.
    register_static_native_plugins(app, &config.static_native_plugins);
    // Native Rust scripts ride the same plugin vehicle: probe every loaded and
    // static-linked plugin for the `_acacia_scripts_v1` payload and, for the
    // plugins that carry it, register the scripts, mint their ECS columns, and
    // install the lifecycle systems + teardown. A hard error (ABI mismatch,
    // malformed manifest, or a cross-language id collision) is a fatal boot
    // failure. A clean no-op when the `scripting-rs` feature is off or no plugin
    // carries scripts. Runs after both plugin-load passes so every plugin is
    // present, and before script attach so the columns exist first.
    if let Err(err) =
        crate::rust_scripts::wire_native_rust_scripts(app, &config.static_native_plugins)
    {
        if handle_startup_error(app, format!("failed to wire native Rust scripts: {err}")) {
            return;
        }
    }
    // Pre-populate DataBridge with every .acaciadata before scripts run so
    // Assets.Load<T : AcaciaData> from inside Update short-circuits at
    // DataBridge.GetCached and avoids the nested-FFI world-borrow path.
    // Ordering: after managed-script initialization when enabled (DataBridge
    // needs its RegisterDataType calls) and before startup-node script attach.
    #[cfg(feature = "scripting")]
    acacia_script_cs::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None);
    // Cache C#-consumed project settings into the managed DataBridge under their
    // `settings://<stem>` stable ids. Native providers were already applied as
    // resources by `load_all_settings`; this mirror feeds `ProjectSettings.Get<T>()`.
    // Must run before the renderer merge below, which resolves the project's
    // configured renderer through that managed lookup.
    #[cfg(feature = "scripting")]
    acacia_script_cs::ffi::data_asset::pre_cache_project_settings(&mut app.world, data_dir);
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
    if let Err(err) = load_startup_node(app, data_dir, &config) {
        if handle_startup_error(app, format!("failed to load startup world: {err}")) {
            return;
        }
    }
    // Attach authored native Rust scripts on the startup world before the managed
    // boot attach below: the native attach router is single-owner over
    // `PendingScriptFields` (it removes each native name as it attaches), so it
    // must run first or the managed pass would try to attach a name a native
    // script already claimed. A no-op when no native scripts are wired.
    if let Err(err) = crate::rust_scripts::run_native_boot_attach(app) {
        if handle_startup_error(app, err) {
            return;
        }
    }
    #[cfg(feature = "scripting")]
    {
        let attach = attach_pending_managed_scripts_report(&mut app.world);
        if attach.failed > 0 {
            let details = if attach.failed_details.is_empty() {
                attach.attempted_names.join(", ")
            } else {
                attach.failed_details.join("; ")
            };
            let message = format!(
                "failed to attach {}/{} authored managed scripts: {details}",
                attach.failed, attach.attempted
            );
            if handle_startup_error(app, message) {
                return;
            }
        }
    }
    // Node assets spawned at runtime carry the same PendingScriptFields the
    // boot pass above drains; drain again at end of frame so their authored
    // scripts attach. PostRender runs after every script dispatch phase, so a
    // spawn from any lifecycle callback is picked up the same frame.
    #[cfg(feature = "scripting")]
    install_pending_managed_script_attach_pass(app);
    ensure_visible_world(app);
}

#[cfg(feature = "server")]
fn validate_server_data_dir(data_dir: &std::path::Path) -> Result<(), String> {
    for required in ["runtime.bin", "catalog.bin"] {
        let path = data_dir.join(required);
        if !path.is_file() {
            return Err(format!(
                "dedicated-server data is incomplete: required file {} is missing",
                path.display()
            ));
        }
    }
    Ok(())
}

fn handle_startup_error(app: &mut App, message: impl Into<String>) -> bool {
    StartupFailure::record(app, message);
    true
}

#[cfg(test)]
mod strict_tests {
    use super::*;

    #[test]
    fn malformed_runtime_metadata_is_fatal_for_players() {
        let data_dir = tempfile::tempdir().unwrap();
        std::fs::write(data_dir.path().join("catalog.bin"), b"").unwrap();
        std::fs::write(
            data_dir.path().join("runtime.bin"),
            b"not a binary manifest",
        )
        .unwrap();
        let mut app = App::new();

        boot_project_from_data_dir(&mut app, data_dir.path());

        let failure = app.world.resource::<StartupFailure>();
        assert!(failure
            .summary()
            .contains("failed to load runtime metadata"));
    }
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::*;

    /// A minimal, graphics-disabled binary runtime manifest, used to satisfy the
    /// server required-files gate without exercising the (separate) decode-error
    /// path.
    fn encode_minimal_runtime_manifest() -> Vec<u8> {
        use acacia_loader::{
            GraphicsManifest, GraphicsPreference, RuntimeManifest, SoftwareAdapterPolicy,
        };
        acacia_loader::binary_manifest::encode(&RuntimeManifest {
            project_name: String::new(),
            startup_world: None,
            startup_node_bin: None,
            engine_packages: Vec::new(),
            project_settings: Vec::new(),
            graphics: GraphicsManifest {
                device_preference: GraphicsPreference::Auto,
                software_adapter: SoftwareAdapterPolicy::Forbid,
                adapter_index: None,
            },
            isometric_angle: None,
            y_sort_scale: None,
            max_save_slots: 10,
            persistence_encryption: "none".to_string(),
            persistence_integrity: "none".to_string(),
            persistence_secret_key_env: None,
            static_native_plugins: Vec::new(),
            native_plugins: Vec::new(),
        })
    }

    #[test]
    fn empty_data_directory_records_a_fatal_server_startup_error() {
        let data_dir = tempfile::tempdir().unwrap();
        let mut app = App::new();

        boot_project_from_data_dir(&mut app, data_dir.path());

        let failure = app.world.resource::<StartupFailure>();
        assert!(failure.summary().contains("runtime.bin"));
    }

    #[test]
    fn missing_catalog_records_a_fatal_server_startup_error() {
        let data_dir = tempfile::tempdir().unwrap();
        std::fs::write(
            data_dir.path().join("runtime.bin"),
            encode_minimal_runtime_manifest(),
        )
        .unwrap();
        let mut app = App::new();

        boot_project_from_data_dir(&mut app, data_dir.path());

        let failure = app.world.resource::<StartupFailure>();
        assert!(failure.summary().contains("catalog.bin"));
    }

    #[test]
    fn malformed_runtime_metadata_records_a_fatal_server_startup_error() {
        let data_dir = tempfile::tempdir().unwrap();
        std::fs::write(data_dir.path().join("catalog.bin"), b"").unwrap();
        std::fs::write(
            data_dir.path().join("runtime.bin"),
            b"not a binary manifest",
        )
        .unwrap();
        let mut app = App::new();

        boot_project_from_data_dir(&mut app, data_dir.path());

        let failure = app.world.resource::<StartupFailure>();
        assert_eq!(failure.errors().len(), 1);
        assert!(failure
            .summary()
            .contains("failed to load runtime metadata"));
    }

    #[test]
    fn malformed_project_settings_record_a_fatal_server_startup_error() {
        let data_dir = tempfile::tempdir().unwrap();
        std::fs::write(
            data_dir.path().join("runtime.bin"),
            encode_minimal_runtime_manifest(),
        )
        .unwrap();
        std::fs::write(
            data_dir.path().join("catalog.bin"),
            acacia_loader::BinaryCatalog::encode(&[], &[]),
        )
        .unwrap();
        let settings_dir = acacia_app::SettingsScope::Project.directory(data_dir.path());
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(settings_dir.join("physics2d.acaciadata"), "not = [valid").unwrap();
        let mut app = App::new();
        app.add_plugins(acacia_app::ServerPlugins);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);

        boot_project_from_data_dir(&mut app, data_dir.path());

        let failure = app.world.resource::<StartupFailure>();
        assert!(failure
            .summary()
            .contains("failed to load project settings"));
        assert!(failure.summary().contains("physics2d.acaciadata"));
    }
}
