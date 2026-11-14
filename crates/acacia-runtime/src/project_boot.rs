use acacia_app::App;

use crate::StartupFailure;
#[cfg(feature = "native-plugin-embedded")]
use crate::managed_scripts::load_embedded_native_plugins;
#[cfg(feature = "scripting")]
use crate::managed_scripts::load_managed_scripts;
#[cfg(feature = "native-plugin-dylib")]
use crate::managed_scripts::load_native_plugins;
#[cfg(feature = "acacia-persistence")]
use crate::persistence::configure_persistence;
#[cfg(feature = "acacia-rendering")]
use crate::world_boot::apply_project_renderer_merge;
use crate::{
    RuntimeConfig,
    asset_data::{discover_data_dir, mount_asset_data},
    project_time::configure_fixed_timestep,
    world_boot::load_startup_node,
};
#[cfg(any(feature = "scripting", feature = "scripting-rs"))]
use crate::{absorb_unroutable_scripts, install_pending_script_attach_pass, route_pending_scripts};

pub(crate) fn load_project(
    app: &mut App,
    data_dir: Option<std::path::PathBuf>,
    overrides: &crate::EnvOverrides,
) -> Option<(std::path::PathBuf, RuntimeConfig)> {
    load_discovered_project(
        app,
        data_dir.or_else(|| discover_data_dir(overrides.data_dir.as_deref())),
    )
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
    acacia_engine_identity::report_runtime(&config.engine_identity);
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
    if let Err(err) = configure_persistence(
        app,
        &config,
        #[cfg(feature = "project-tests")]
        options.map(|options| options.user_root.as_path()),
    ) {
        StartupFailure::record(app, err);
        return;
    }
    if let Err(err) = mount_asset_data(app, data_dir) {
        StartupFailure::record(app, format!("failed to mount runtime asset data: {err}"));
        return;
    }
    // Apply project settings (e.g. the InputSettings action map) from
    // `<data_dir>/settings/project/*.acaciadata`. The CLI stages this directory
    // under `data/` so the actions behind the generated input handles used by
    // gameplay scripts read the project's authored bindings instead of
    // defaults. `load_all_settings` scans `<project_path>/settings/project/`,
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
    if let Err(err) = configure_fixed_timestep(app, &config.engine_packages) {
        StartupFailure::record(app, err);
        return;
    }
    if let Err(err) = validate_color_space(app, &config) {
        StartupFailure::record(app, err);
        return;
    }
    crate::plugins::base::start_audio_output(app, &config);
    let info = AppBootInfo {
        data_dir: data_dir.to_owned(),
        startup_world: config.startup_world.clone(),
        startup_node_bin: config.startup_node_bin.clone(),
        engine_identity: config.engine_identity.clone(),
        engine_packages: config.engine_packages.clone(),
    };
    #[cfg(feature = "application")]
    if let Err(error) = crate::application::install(app, &info) {
        StartupFailure::record(
            app,
            format!("failed to install application services: {error}"),
        );
        return;
    }
    // Plugins come before managed scripts: managed startup code can call one, and
    // loading it is what lets a plugin refuse to run before any game code starts.
    #[cfg(feature = "native-plugin-dylib")]
    if let Err(err) = load_native_plugins(app, data_dir, &config.native_plugins) {
        StartupFailure::record(app, err);
        return;
    }
    #[cfg(feature = "native-plugin-embedded")]
    if let Err(err) = load_embedded_native_plugins(app, &config.embedded_native_plugins) {
        StartupFailure::record(app, err);
        return;
    }
    #[cfg(feature = "scripting")]
    {
        if let Err(err) = load_managed_scripts(app, data_dir) {
            StartupFailure::record(app, format!("failed to load managed scripts: {err}"));
            return;
        }
    }
    // Rust scripts are compiled into this binary, so wiring no longer depends on
    // a native-plugin vehicle being selected.
    #[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
    if let Err(err) = crate::NativeScriptHost::wire(app) {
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
    if let Some(prepare) = before_script_attach
        && let Err(error) = prepare(app, &info)
    {
        StartupFailure::record(app, format!("failed to prepare application: {error}"));
        #[cfg(any(
            feature = "project-tests",
            feature = "scripting",
            feature = "scripting-rs"
        ))]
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
            StartupFailure::record(app, err);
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
        .get_resource::<acacia_app::PlayerConfig>()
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
    use acacia_loader::{
        GraphicsManifest, GraphicsPreference, RendererManifest, RuntimeManifest,
        SoftwareAdapterPolicy,
    };
    acacia_loader::binary_manifest::encode(&RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: String::new(),
        startup_world: None,
        startup_node_bin: None,
        engine_packages: packages
            .iter()
            .map(|package| (*package).to_string())
            .collect(),
        project_settings: Vec::new(),
        graphics: GraphicsManifest {
            device_preference: GraphicsPreference::Auto,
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
        renderers: RendererManifest::default(),
    })
    .expect("test runtime manifest should encode")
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
