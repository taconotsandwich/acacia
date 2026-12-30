use acacia_app::{App, LaunchValues, engine::LaunchValuesState};
use acacia_loader::StartupWorldPaths;

use crate::StartupError;
#[cfg(feature = "native-plugin-embedded")]
use crate::managed_scripts::load_embedded_native_plugins;
#[cfg(feature = "scripting")]
use crate::managed_scripts::load_managed_scripts;
#[cfg(feature = "native-plugin-dylib")]
use crate::managed_scripts::load_native_plugins;
#[cfg(feature = "acacia-persistence")]
use crate::persistence::configure_persistence;
use crate::{
    RuntimeConfig,
    asset_data::{discover_data_dir, mount_asset_data},
    launch::{DATA_DIR, WORLD_STARTUP, launch_value},
    project_time::configure_fixed_timestep,
    world_boot::load_startup_node,
};
#[cfg(any(feature = "scripting", feature = "scripting-rs"))]
use crate::{absorb_unroutable_scripts, install_pending_script_attach_pass, route_pending_scripts};

pub(crate) fn load_project(
    app: &mut App,
    data_dir: Option<std::path::PathBuf>,
) -> Option<(std::path::PathBuf, RuntimeConfig)> {
    let data_dir = data_dir.or_else(|| {
        let values = app.world.resource::<LaunchValues>();
        discover_data_dir(launch_value(&values, DATA_DIR).map(std::path::Path::new))
    });
    let (data_dir, mut config) = load_discovered_project(app, data_dir)?;
    LaunchValuesState::of_mut(&mut app.world.resource_mut::<LaunchValues>())
        .set_all_if_unset(config.launch.iter().cloned());
    // A dedicated server has no view, so it leaves the key that names one alone.
    #[cfg(not(feature = "server"))]
    {
        let output = crate::player_output(&app.world.resource::<LaunchValues>());
        match output {
            Ok(output) => config.output = output,
            Err(error) => {
                StartupError::record(app, error.summary());
                return None;
            }
        }
    }
    let selected = select_startup_world(&app.world.resource::<LaunchValues>(), &data_dir, &mut config);
    if let Err(error) = selected {
        StartupError::record(app, error);
        return None;
    }
    Some((data_dir, config))
}

/// Put the world [`WORLD_STARTUP`] names in place of the build's. Everything
/// after this reads the config, so the log and [`AppBootInfo`] name the world
/// that loads.
fn select_startup_world(
    values: &LaunchValues,
    data_dir: &std::path::Path,
    config: &mut RuntimeConfig,
) -> Result<(), String> {
    let Some(path) = launch_value(values, WORLD_STARTUP) else {
        return Ok(());
    };
    let world = StartupWorldPaths::new(path).map_err(|error| format!("{WORLD_STARTUP}: {error}"))?;
    if !data_dir.join(world.packed()).is_file() {
        return Err(format!(
            "{WORLD_STARTUP}: this build has no world '{path}'; only worlds under assets/worlds/ are packed"
        ));
    }
    config.startup_world = Some(world.source().to_owned());
    config.startup_node_bin = Some(world.packed().to_owned());
    Ok(())
}

fn load_discovered_project(
    app: &mut App,
    data_dir: Option<std::path::PathBuf>,
) -> Option<(std::path::PathBuf, RuntimeConfig)> {
    let Some(data_dir) = data_dir else {
        StartupError::record(app, "runtime data directory not found");
        return None;
    };
    load_project_from_data_dir(app, data_dir)
}

fn load_project_from_data_dir(
    app: &mut App,
    data_dir: std::path::PathBuf,
) -> Option<(std::path::PathBuf, RuntimeConfig)> {
    if let Err(error) = validate_data_dir(&data_dir) {
        StartupError::record(app, error);
        return None;
    }

    let config = match RuntimeConfig::load(&data_dir) {
        Ok(config) => config,
        Err(err) => {
            StartupError::record(
                app,
                format!("failed to load runtime metadata from {}: {err}", data_dir.display()),
            );
            return None;
        }
    };
    Some((data_dir, config))
}

#[cfg(feature = "project-tests")]
use crate::{TestAppMode, TestAppOptions};

use crate::AppBootInfo;
use crate::boot::AppBootHook;

pub(crate) fn boot_project(
    app: &mut App,
    data_dir: &std::path::Path,
    config: RuntimeConfig,
    before_script_attach: Option<AppBootHook<'_>>,
    #[cfg(feature = "project-tests")] options: Option<&TestAppOptions>,
) {
    let player = crate::player_composition::PlayerComposition { config };
    let config = &player.config;
    acacia_engine_identity::report_runtime(&config.engine_identity);
    if let Err(error) = validate_native_plugin_product(config) {
        StartupError::record(app, error);
        return;
    }
    if !config.project_name.is_empty() {
        tracing::info!("starting Acacia project '{}'", config.project_name);
    }

    #[cfg(feature = "acacia-persistence")]
    if let Err(err) = configure_persistence(
        app,
        config,
        #[cfg(feature = "project-tests")]
        options.map(|options| options.user_root.as_path()),
    ) {
        StartupError::record(app, format!("failed to configure persistence: {err}"));
        return;
    }
    if let Err(err) = mount_asset_data(app, data_dir) {
        StartupError::record(app, format!("failed to mount runtime asset data: {err}"));
        return;
    }
    // Apply engine settings (e.g. the InputSettings action map) from
    // `<data_dir>/settings/{player,project}/*.acaciadata`. Project-scope files
    // whose keys have no engine provider wait in `PendingProjectSettings` until
    // C# and Rust scripts register their `[ProjectSettings]`/`#[project_settings]`
    // claims below.
    let settings_report =
        acacia_app::load_all_settings_with_policy(&mut app.world, data_dir, acacia_app::UnownedProjectSettings::Defer);
    if !settings_report.is_success() {
        StartupError::record(
            app,
            format!("failed to load project settings: {}", settings_report.summary()),
        );
        return;
    }
    player.apply_window_settings(app, &config.project_name);
    if let Err(err) = configure_fixed_timestep(app, &config.engine_packages) {
        StartupError::record(app, err.to_string());
        return;
    }
    if let Err(err) = validate_color_space(app, config) {
        StartupError::record(app, err);
        return;
    }
    crate::plugins::base::start_audio_output(app, config);
    let info = AppBootInfo {
        data_dir: data_dir.to_owned(),
        startup_world: config.startup_world.clone(),
        startup_node_bin: config.startup_node_bin.clone(),
        engine_identity: config.engine_identity.clone(),
        engine_packages: config.engine_packages.clone(),
    };
    #[cfg(feature = "application")]
    if let Err(error) = crate::application::install(app, &info) {
        StartupError::record_error(
            app,
            format!("failed to install application services: {error}"),
            Box::new(error),
        );
        return;
    }
    // Plugins come before managed scripts: managed startup code can call one, and
    // loading it is what lets a plugin refuse to run before any game code starts.
    #[cfg(feature = "native-plugin-dylib")]
    if let Err(err) = load_native_plugins(app, data_dir, &config.native_plugins) {
        StartupError::record(app, err);
        return;
    }
    #[cfg(feature = "native-plugin-embedded")]
    if let Err(err) = load_embedded_native_plugins(app, &config.embedded_native_plugins) {
        StartupError::record(app, err);
        return;
    }
    #[cfg(feature = "scripting")]
    {
        if let Err(err) = load_managed_scripts(app, data_dir) {
            StartupError::record(app, format!("failed to load managed scripts: {err}"));
            return;
        }
    }
    // Rust scripts are compiled into this binary, so wiring no longer depends on
    // a native-plugin vehicle being selected.
    #[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
    if let Err(err) = crate::NativeScriptHost::wire(app) {
        StartupError::record(app, format!("failed to wire native Rust scripts: {err}"));
        return;
    }
    // Finalize script-claimed `settings/project/*.acaciadata` files once both
    // C# and Rust scripts have registered and before any script callback runs.
    let script_settings_report = crate::finalize_runtime_project_settings(&mut app.world);
    if !script_settings_report.is_success() {
        StartupError::record(
            app,
            format!("failed to load project settings: {}", script_settings_report.summary()),
        );
        return;
    }
    // Pre-populate DataBridge with every .acaciadata before scripts run so
    // Assets.Load<T : AcaciaData> from inside Update short-circuits at
    // DataBridge.GetCached and avoids the nested-FFI world-borrow path.
    // Ordering: after managed-script initialization when enabled (DataBridge
    // needs its RegisterDataType calls) and before startup-node script attach.
    #[cfg(feature = "scripting")]
    if let Err(error) = acacia_script_cs::ffi::data_asset::pre_cache_acaciadata(&mut app.world, None) {
        StartupError::record(app, error.to_string());
        return;
    }
    // Cache C#-consumed project settings (engine and script-owned) into the
    // managed DataBridge under their `settings://<stem>` stable ids.
    #[cfg(feature = "scripting")]
    {
        let native_claims = crate::runtime_native_project_settings_claims(&app.world);
        if let Err(error) = acacia_script_cs::ffi::data_asset::pre_cache_project_settings_with_native_claims(
            &mut app.world,
            data_dir,
            &native_claims,
        ) {
            StartupError::record(app, error.to_string());
            return;
        }
    }
    // The camera renderers assemble before the startup node and the first
    // frame, from what the plugins registered and the renderers the build
    // baked.
    if let Err(error) = player.apply_renderers(app) {
        StartupError::record(app, error.to_string());
        return;
    }
    if let Err(err) = load_startup_node(app, data_dir, config) {
        StartupError::record(app, format!("failed to load startup world: {err}"));
        return;
    }
    if let Some(prepare) = before_script_attach
        && let Err(error) = prepare(app, &info)
    {
        StartupError::record_error(app, format!("failed to prepare application: {error}"), error);
        #[cfg(any(feature = "project-tests", feature = "scripting", feature = "scripting-rs"))]
        return;
    }
    #[cfg(feature = "project-tests")]
    if options.is_some_and(|options| options.mode == TestAppMode::Discover) {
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
            StartupError::record(app, err);
            return;
        }
    }
    // Node assets spawned at runtime carry the same PendingScriptFields the
    // boot pass above drains; drain again at end of frame so their authored
    // scripts attach. The pass ends every frame, rendered or not: at
    // PostRender, or through `end_unrendered_frame` when the frame does not
    // render. Either way it follows every script dispatch phase the frame
    // ran, so a spawn from any lifecycle callback is picked up the same frame.
    #[cfg(any(feature = "scripting", feature = "scripting-rs"))]
    install_pending_script_attach_pass(app);
}

/// A product boots the plugin lists it was built to load. One built with both
/// features links some plugins and loads built libraries beside them.
fn validate_native_plugin_product(config: &RuntimeConfig) -> Result<(), String> {
    let dylib = cfg!(feature = "native-plugin-dylib");
    let embedded = cfg!(feature = "native-plugin-embedded");
    if !dylib && !config.native_plugins.is_empty() {
        return Err(if embedded {
            "embedded runtime product cannot boot native plugin dylib metadata".to_string()
        } else {
            "runtime product was built without native plugin support".to_string()
        });
    }
    if !embedded && !config.embedded_native_plugins.is_empty() {
        return Err(if dylib {
            "dylib runtime product cannot boot embedded native plugin metadata".to_string()
        } else {
            "runtime product was built without native plugin support".to_string()
        });
    }
    if embedded && config.embedded_native_plugins.is_empty() {
        return Err(format!(
            "embedded runtime product requires at least one native plugin, found {}",
            config.embedded_native_plugins.len()
        ));
    }
    Ok(())
}

/// A gamma window surface stores encoded color. The UI renderer encodes what
/// it writes to such a surface, but 2D lighting, particles, the 3D passes and
/// the post effects write linear color, so gamma is refused for a composition
/// with a 2D, 3D or post renderer.
fn validate_color_space(app: &App, config: &RuntimeConfig) -> Result<(), String> {
    let gamma = app
        .world
        .get_resource::<acacia_app::PlayerSettings>()
        .is_some_and(|player| player.color_space == acacia_app::ColorSpace::Gamma);
    if !gamma {
        return Ok(());
    }
    match ["acacia-rendering2d", "acacia-rendering3d", "acacia-post"]
        .into_iter()
        .find(|package| config.has_package(package))
    {
        Some(package) => Err(format!(
            "settings/player/player.acaciadata color_space \"gamma\" needs a composition that draws only UI, but it has {package}"
        )),
        None => Ok(()),
    }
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
    encode_runtime_manifest_with_packages(&[])
}

#[cfg(test)]
pub(crate) fn encode_runtime_manifest_with_packages(packages: &[&str]) -> Vec<u8> {
    use acacia_core::{DevicePreference, SoftwareAdapterPolicy};
    use acacia_loader::{GraphicsManifest, RendererManifest, RuntimeManifest};
    acacia_loader::binary_manifest::encode(&RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: String::new(),
        save_name: String::new(),
        startup_world: None,
        startup_node_bin: None,
        engine_packages: packages.iter().map(|package| (*package).to_string()).collect(),
        project_settings: Vec::new(),
        graphics: GraphicsManifest {
            device_preference: DevicePreference::Auto,
            software_adapter: SoftwareAdapterPolicy::Forbid,
        },
        max_save_slots: 10,
        persistence_encryption: "none".to_string(),
        persistence_integrity: "none".to_string(),
        persistence_secret_key_env: None,
        // An embedded product refuses a manifest that names no linked plugin.
        embedded_native_plugins: if cfg!(feature = "native-plugin-embedded") {
            vec!["gameplay".to_string()]
        } else {
            Vec::new()
        },
        native_plugins: Vec::new(),
        launch: Vec::new(),
        renderers: RendererManifest::default(),
    })
    .expect("test runtime manifest should encode")
}

/// Pack `launch` into the `runtime.bin` a test wrote to `data_dir`.
#[cfg(all(test, any(feature = "scripting-rs", not(feature = "native-plugin-embedded"))))]
pub(crate) fn pack_launch_values(data_dir: &std::path::Path, launch: &[(&str, &str)]) {
    let path = data_dir.join("runtime.bin");
    let mut manifest = acacia_loader::binary_manifest::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
    manifest.launch = launch
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    std::fs::write(path, acacia_loader::binary_manifest::encode(&manifest).unwrap()).unwrap();
}

#[cfg(test)]
pub(crate) fn boot_project_from_data_dir(app: &mut App, data_dir: &std::path::Path) {
    let Some((data_dir, config)) = load_project_from_data_dir(app, data_dir.to_path_buf()) else {
        return;
    };
    boot_project(
        app,
        &data_dir,
        config,
        None,
        #[cfg(feature = "project-tests")]
        None,
    );
}

#[cfg(test)]
#[path = "tests/project_boot/strict_tests/mod.rs"]
mod strict_tests;

#[cfg(all(test, feature = "server"))]
#[path = "tests/project_boot/mod.rs"]
mod tests;
