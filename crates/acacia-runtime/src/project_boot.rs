use acacia_app::App;

#[cfg(feature = "scripting")]
use crate::managed_scripts::load_managed_scripts;
#[cfg(feature = "native-plugin-dylib")]
use crate::managed_scripts::load_native_plugins;
#[cfg(feature = "native-plugin-embedded")]
use crate::managed_scripts::register_embedded_native_plugins;
#[cfg(feature = "acacia-persistence")]
use crate::persistence::configure_persistence;
#[cfg(feature = "acacia-rendering")]
use crate::world_boot::apply_project_renderer_merge;
use crate::StartupFailure;
#[cfg(any(feature = "scripting", feature = "scripting-rs"))]
use crate::{absorb_unroutable_scripts, install_pending_script_attach_pass, route_pending_scripts};
use crate::{
    asset_data::{discover_data_dir, mount_asset_data},
    project_time::configure_fixed_timestep,
    world_boot::load_startup_node,
    RuntimeConfig,
};

pub(crate) fn load_project(app: &mut App) -> Option<(std::path::PathBuf, RuntimeConfig)> {
    load_discovered_project(app, discover_data_dir())
}

fn load_discovered_project(
    app: &mut App,
    data_dir: Option<std::path::PathBuf>,
) -> Option<(std::path::PathBuf, RuntimeConfig)> {
    let Some(data_dir) = data_dir else {
        StartupFailure::record(app, "runtime data directory not found");
        return None;
    };
    load_project_from_data_dir(app, data_dir)
}

fn load_project_from_data_dir(
    app: &mut App,
    data_dir: std::path::PathBuf,
) -> Option<(std::path::PathBuf, RuntimeConfig)> {
    if let Err(error) = validate_data_dir(&data_dir) {
        StartupFailure::record(app, error);
        return None;
    }

    let config = match RuntimeConfig::load(&data_dir) {
        Ok(config) => config,
        Err(err) => {
            StartupFailure::record(
                app,
                format!(
                    "failed to load runtime metadata from {}: {err}",
                    data_dir.display()
                ),
            );
            return None;
        }
    };
    Some((data_dir, config))
}

pub(crate) fn boot_project(app: &mut App, data_dir: &std::path::Path, config: RuntimeConfig) {
    if let Err(error) = validate_native_plugin_product(&config) {
        StartupFailure::record(app, error);
        return;
    }
    if !config.project_name.is_empty() {
        tracing::info!("starting Acacia project '{}'", config.project_name);
        #[cfg(feature = "internal-window")]
        if let Some(window) = app.world.get_resource_mut::<acacia_window::WindowState>() {
            window.title = config.project_name.clone();
        }
    }

    #[cfg(feature = "acacia-persistence")]
    if let Err(err) = configure_persistence(app, &config) {
        StartupFailure::record(app, err);
        return;
    }
    if let Err(err) = mount_asset_data(app, data_dir) {
        StartupFailure::record(app, format!("failed to mount runtime asset data: {err}"));
        return;
    }
    // Apply project settings (e.g. the InputSettings action map) from
    // `<data_dir>/settings/project/*.acaciadata`. The CLI stages this directory
    // under `data/` so the action-map lookups (`Input.ResolveAction`) used by
    // gameplay scripts resolve against the project's authored bindings instead
    // of defaults. `load_all_settings` scans `<project_path>/settings/project/`,
    // so the directory that *contains* `settings/project/` is `data_dir`.
    let settings_report = acacia_app::load_all_settings(&mut app.world, data_dir);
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
    if let Err(err) = configure_fixed_timestep(app, &config) {
        StartupFailure::record(app, err);
        return;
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
    #[cfg(feature = "native-plugin-dylib")]
    if let Err(err) = load_native_plugins(app, data_dir, &config.native_plugins) {
        StartupFailure::record(app, err);
        return;
    }
    #[cfg(feature = "native-plugin-embedded")]
    register_embedded_native_plugins(app, &config.embedded_native_plugins);
    #[cfg(all(
        feature = "scripting-rs",
        any(feature = "native-plugin-dylib", feature = "native-plugin-embedded")
    ))]
    if let Err(err) = crate::NativeScriptHost::wire(app, &config.embedded_native_plugins) {
        StartupFailure::record(app, format!("failed to wire native Rust scripts: {err}"));
        return;
    }
    // Pre-populate DataBridge with every .acaciadata before scripts run so
    // Assets.Load<T : AcaciaData> from inside Update short-circuits at
    // DataBridge.GetCached and avoids the nested-FFI world-borrow path.
    // Ordering: after managed-script initialization when enabled (DataBridge
    // needs its RegisterDataType calls) and before startup-node script attach.
    #[cfg(feature = "scripting")]
    if let Err(error) =
        acacia_script_cs::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None)
    {
        StartupFailure::record(app, error);
        return;
    }
    // Cache C#-consumed project settings into the managed DataBridge under their
    // `settings://<stem>` stable ids. Native providers were already applied as
    // resources by `load_all_settings`; this mirror feeds `ProjectSettings.Get<T>()`.
    #[cfg(feature = "scripting")]
    if let Err(error) =
        acacia_script_cs::ffi::data_asset::pre_cache_project_settings(&mut app.world, data_dir)
    {
        StartupFailure::record(app, error);
        return;
    }
    // Additive startup merge: layer the project's authored camera renderer --
    // compiled to a binary payload at build time and carried in the runtime
    // config -- onto the plugin-assembled pipeline through the render crate's
    // constructor registry, before the startup node and first frame. A clean
    // no-op when the build baked no renderer for the active camera source; a
    // loud failure on a malformed payload, an unknown feature, or a build whose
    // packages registered no constructors.
    //
    // Only invoked when this binary has a renderer at all. Headless/server
    // builds compile the render feature out of the host entirely, so there is no
    // pipeline to merge onto; skipping is the clean no-op the merge already
    // promises for renderer-less runs.
    #[cfg(feature = "acacia-rendering")]
    if let Err(error) = apply_project_renderer_merge(&mut app.world, &config) {
        StartupFailure::record(app, error);
        return;
    }
    if let Err(err) = load_startup_node(app, data_dir, &config) {
        StartupFailure::record(app, format!("failed to load startup world: {err}"));
        return;
    }
    // Unity parity: an authored script the engine cannot place -- deleted,
    // renamed, or owned by no selected script host -- warns once through the
    // per-frame diagnostic and is skipped, keeping its authored fields on the
    // entity for a later retry. One such script must not brick a shipped
    // player, so only integrity failures (FFI, managed-call, response protocol,
    // an absent scripting runtime) record a startup failure here.
    #[cfg(any(feature = "scripting", feature = "scripting-rs"))]
    {
        let routing = route_pending_scripts(&mut app.world);
        if let Err(err) = absorb_unroutable_scripts(&mut app.world, routing) {
            StartupFailure::record(app, err);
            return;
        }
    }
    // Node assets spawned at runtime carry the same PendingScriptFields the
    // boot pass above drains; drain again at end of frame so their authored
    // scripts attach. PostRender runs after every script dispatch phase, so a
    // spawn from any lifecycle callback is picked up the same frame.
    #[cfg(any(feature = "scripting", feature = "scripting-rs"))]
    install_pending_script_attach_pass(app);
}

fn validate_native_plugin_product(config: &RuntimeConfig) -> Result<(), String> {
    #[cfg(feature = "native-plugin-dylib")]
    {
        if !config.embedded_native_plugins.is_empty() {
            return Err(
                "dylib runtime product cannot boot embedded native plugin metadata".to_string(),
            );
        }
    }
    #[cfg(feature = "native-plugin-embedded")]
    {
        if !config.native_plugins.is_empty() {
            return Err(
                "embedded runtime product cannot boot native plugin dylib metadata".to_string(),
            );
        }
        if config.embedded_native_plugins.len() != 1 {
            return Err(format!(
                "embedded runtime product requires exactly one native plugin, found {}",
                config.embedded_native_plugins.len()
            ));
        }
    }
    #[cfg(not(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded")))]
    {
        if !config.native_plugins.is_empty() || !config.embedded_native_plugins.is_empty() {
            return Err("runtime product was built without native plugin support".to_string());
        }
    }
    Ok(())
}

fn validate_data_dir(data_dir: &std::path::Path) -> Result<(), String> {
    for required in ["runtime.bin", "catalog.bin"] {
        let path = data_dir.join(required);
        if !path.is_file() {
            return Err(format!(
                "runtime data directory is incomplete: required file {} is missing",
                path.display()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn encode_minimal_runtime_manifest() -> Vec<u8> {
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
        },
        isometric_angle: None,
        y_sort_scale: None,
        max_save_slots: 10,
        persistence_encryption: "none".to_string(),
        persistence_integrity: "none".to_string(),
        persistence_secret_key_env: None,
        embedded_native_plugins: Vec::new(),
        native_plugins: Vec::new(),
        renderer_pipeline: None,
    })
}

#[cfg(test)]
pub(crate) fn boot_project_from_data_dir(app: &mut App, data_dir: &std::path::Path) {
    let Some((data_dir, config)) = load_project_from_data_dir(app, data_dir.to_path_buf()) else {
        return;
    };
    boot_project(app, &data_dir, config);
}

#[cfg(test)]
mod strict_tests {
    use super::*;

    #[test]
    fn missing_runtime_data_directory_is_fatal_for_players() {
        let mut app = App::new();

        let project = load_discovered_project(&mut app, None);

        assert!(project.is_none());
        let failure = app.world.resource::<StartupFailure>();
        assert_eq!(failure.summary(), "runtime data directory not found");
    }

    #[test]
    fn missing_runtime_metadata_is_fatal_for_players() {
        let data_dir = tempfile::tempdir().unwrap();
        std::fs::write(data_dir.path().join("catalog.bin"), b"").unwrap();
        let mut app = App::new();

        let project = load_project_from_data_dir(&mut app, data_dir.path().to_path_buf());

        assert!(project.is_none());
        let failure = app.world.resource::<StartupFailure>();
        assert!(failure.summary().contains("required file"));
        assert!(failure.summary().contains("runtime.bin"));
    }

    #[test]
    fn runtime_config_loader_rejects_missing_manifest() {
        let data_dir = tempfile::tempdir().unwrap();

        assert!(RuntimeConfig::load(data_dir.path()).is_err());
    }

    #[test]
    fn runtime_config_without_startup_world_remains_valid() {
        let data_dir = tempfile::tempdir().unwrap();
        let mut app = App::new();

        let result = load_startup_node(&mut app, data_dir.path(), &RuntimeConfig::default());

        assert!(result.is_ok());
        assert!(app.world.get_resource::<StartupFailure>().is_none());
    }

    #[cfg(feature = "native-plugin-dylib")]
    #[test]
    fn dylib_product_rejects_embedded_plugin_metadata() {
        let config = RuntimeConfig {
            embedded_native_plugins: vec!["gameplay".to_string()],
            ..RuntimeConfig::default()
        };

        assert_eq!(
            validate_native_plugin_product(&config),
            Err("dylib runtime product cannot boot embedded native plugin metadata".to_string())
        );
    }

    #[cfg(feature = "native-plugin-embedded")]
    #[test]
    fn embedded_product_requires_exactly_one_embedded_plugin() {
        assert_eq!(
            validate_native_plugin_product(&RuntimeConfig::default()),
            Err("embedded runtime product requires exactly one native plugin, found 0".to_string())
        );

        let valid = RuntimeConfig {
            embedded_native_plugins: vec!["gameplay".to_string()],
            ..RuntimeConfig::default()
        };
        assert_eq!(validate_native_plugin_product(&valid), Ok(()));

        let multiple = RuntimeConfig {
            embedded_native_plugins: vec!["gameplay".to_string(), "tools".to_string()],
            ..RuntimeConfig::default()
        };
        assert_eq!(
            validate_native_plugin_product(&multiple),
            Err("embedded runtime product requires exactly one native plugin, found 2".to_string())
        );
    }

    #[cfg(feature = "native-plugin-embedded")]
    #[test]
    fn embedded_product_rejects_dylib_plugin_metadata() {
        let mut native_plugins = std::collections::HashMap::new();
        native_plugins.insert(
            "gameplay".to_string(),
            "plugins/libgameplay.dylib".to_string(),
        );
        let config = RuntimeConfig {
            native_plugins,
            embedded_native_plugins: vec!["gameplay".to_string()],
            ..RuntimeConfig::default()
        };

        assert_eq!(
            validate_native_plugin_product(&config),
            Err("embedded runtime product cannot boot native plugin dylib metadata".to_string())
        );
    }

    #[cfg(not(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded")))]
    #[test]
    fn pluginless_product_rejects_all_native_plugin_metadata() {
        let config = RuntimeConfig {
            embedded_native_plugins: vec!["gameplay".to_string()],
            ..RuntimeConfig::default()
        };

        assert_eq!(
            validate_native_plugin_product(&config),
            Err("runtime product was built without native plugin support".to_string())
        );
        assert_eq!(
            validate_native_plugin_product(&RuntimeConfig::default()),
            Ok(())
        );
    }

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

    #[test]
    fn malformed_project_settings_are_fatal_for_players() {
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
        std::fs::write(
            settings_dir.join("unknown.acaciadata"),
            b"not a baked value",
        )
        .unwrap();
        let mut app = App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);

        boot_project_from_data_dir(&mut app, data_dir.path());

        let failure = app.world.resource::<StartupFailure>();
        assert!(failure
            .summary()
            .contains("failed to load project settings"));
        assert!(failure.summary().contains("unknown.acaciadata"));
    }
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::*;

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
