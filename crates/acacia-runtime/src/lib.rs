use acacia_app::App;
#[cfg(not(feature = "server"))]
use acacia_app::DefaultPlugins;
#[cfg(all(test, any(feature = "acacia-rendering2d", feature = "acacia-video")))]
use acacia_app::MinimalPlugins;
#[cfg(feature = "server")]
use acacia_app::ServerPlugins;
#[cfg(not(target_arch = "wasm32"))]
use acacia_app::{AppExit, ShutdownFailure};
use acacia_ecs::Resource;
pub use acacia_engine_identity::{compiled as engine_identity, EngineBuildIdentity};

#[cfg(all(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
compile_error!(
    "native-plugin-dylib and native-plugin-embedded are mutually exclusive runtime products"
);

// Generated FFI-export retention: defines `retain_generated_ffi_exports()`,
// which references every API-described `#[no_mangle]` export so the linker
// keeps it available for managed P/Invoke resolution. Regenerate with
// acacia-bindgen (see emit_rust_ffi_retain).
#[cfg(feature = "scripting")]
include!("../../../bindings/output/ffi_retain.rs");

#[cfg(target_os = "android")]
pub mod android;
mod asset_data;
mod config;
#[cfg(feature = "scripting")]
mod coreclr_host;
mod error;
mod ffi_exports;
#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
mod graphics;
mod logging;
#[cfg(any(
    not(target_arch = "wasm32"),
    all(
        target_arch = "wasm32",
        feature = "scripting",
        feature = "acacia-rendering",
        feature = "internal-window",
        not(feature = "server")
    )
))]
mod managed_scripts;
#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "scripting-rs"),
    all(
        feature = "scripting",
        any(
            not(target_arch = "wasm32"),
            all(
                target_arch = "wasm32",
                feature = "acacia-rendering",
                feature = "internal-window",
                not(feature = "server")
            )
        )
    )
))]
mod pending_script_diagnostics;
#[cfg(all(
    feature = "scripting",
    any(
        not(target_arch = "wasm32"),
        all(
            target_arch = "wasm32",
            feature = "acacia-rendering",
            feature = "internal-window",
            not(feature = "server")
        )
    )
))]
mod pending_scripts;
#[cfg(feature = "acacia-persistence")]
mod persistence;
mod plugins;
#[cfg(not(target_arch = "wasm32"))]
mod project_boot;
#[cfg(feature = "project-tests")]
mod test_boot;
#[cfg(feature = "project-tests")]
pub use test_boot::{PlayerBootInfo, SoftwareAdapterPolicy, TestAppMode, TestAppOptions};
mod project_time;
#[cfg(all(not(target_arch = "wasm32"), feature = "server"))]
mod server_loop;
// Boot wiring exists only in a player that selected the Rust scripting package.
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
mod rust_scripts;
#[cfg(any(
    test,
    all(
        target_arch = "wasm32",
        feature = "acacia-rendering",
        feature = "internal-window",
        not(feature = "server")
    )
))]
mod web_settings;
// The web boot entry needs a canvas-backed GPU device (`acacia-rendering`, the
// feature shared by both `acacia-rendering2d` and `acacia-rendering3d`) and a
// browser window/winit surface (`internal-window`) to assemble; those are
// the features that provide `acacia_gpu`, `acacia_render`, `acacia_window`
// and `acacia_winit`, all referenced unconditionally inside `web.rs`. The
// render2d-only pipeline calls inside `web.rs` are separately cfg-gated so a
// render3d (no render2d) web build -- e.g. the stock scaffold project --
// still gets a boot entry. A featureless wasm build legitimately has no web
// boot entry at all.
#[cfg(all(
    target_arch = "wasm32",
    feature = "acacia-rendering",
    feature = "internal-window",
    not(feature = "server")
))]
mod web;
#[cfg(all(
    target_arch = "wasm32",
    feature = "project-tests",
    feature = "acacia-rendering",
    feature = "internal-window",
    not(feature = "server")
))]
pub use web::testing::{build_web_test_app, WebTestApp};
mod world_boot;

pub(crate) use config::RuntimeConfig;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub use coreclr_host::{
    shared_coreclr_engine_bridge_dll, shared_coreclr_host, shared_coreclr_host_with_hostfxr,
};
pub(crate) use error::RuntimeError;
#[cfg(feature = "scripting")]
pub use ffi_exports::retain_managed_pinvoke_exports;
pub use logging::init_logging;
#[cfg(all(feature = "scripting", feature = "project-tests"))]
pub use managed_scripts::{dispatch_managed_test, managed_test_host_loaded};
pub use project_time::{apply_controlled_clock, configure_fixed_timestep};

#[derive(Clone, Debug, Default, Eq, PartialEq, thiserror::Error)]
#[error("{}", .errors.join("; "))]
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

#[derive(Debug, thiserror::Error)]
pub enum AppPreparationError {
    #[error("startup failed: {0}")]
    Startup(#[source] StartupFailure),
    #[error("startup failed: {startup}; shutdown also failed: {shutdown}")]
    StartupAndShutdown {
        #[source]
        startup: StartupFailure,
        shutdown: acacia_app::ShutdownFailure,
    },
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, thiserror::Error)]
pub enum HeadlessRunError {
    #[error("startup failed: {0}")]
    Startup(#[source] StartupFailure),
    #[error("shutdown failed: {0}")]
    Shutdown(#[source] ShutdownFailure),
    #[error("startup failed: {startup}; shutdown also failed: {shutdown}")]
    StartupAndShutdown {
        #[source]
        startup: StartupFailure,
        shutdown: ShutdownFailure,
    },
}

#[cfg(not(target_arch = "wasm32"))]
impl From<AppPreparationError> for HeadlessRunError {
    fn from(error: AppPreparationError) -> Self {
        match error {
            AppPreparationError::Startup(startup) => Self::Startup(startup),
            AppPreparationError::StartupAndShutdown { startup, shutdown } => {
                Self::StartupAndShutdown { startup, shutdown }
            }
        }
    }
}

#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub use managed_scripts::{
    abort_managed_play, managed_play_is_loaded, reload_managed_play, setup_managed_play,
    teardown_managed_play, ManagedPlayScriptReloadMode, ManagedPlayScriptReloadReport,
};
#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "scripting-rs"),
    all(
        feature = "scripting",
        any(
            not(target_arch = "wasm32"),
            all(
                target_arch = "wasm32",
                feature = "acacia-rendering",
                feature = "internal-window",
                not(feature = "server")
            )
        )
    )
))]
pub use pending_script_diagnostics::install_pending_script_attach_pass;
#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "scripting-rs"),
    all(
        feature = "scripting",
        any(
            not(target_arch = "wasm32"),
            all(
                target_arch = "wasm32",
                feature = "acacia-rendering",
                feature = "internal-window",
                not(feature = "server")
            )
        )
    )
))]
pub(crate) use pending_script_diagnostics::{absorb_unroutable_scripts, PendingScriptRoutingError};
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
pub use rust_scripts::NativeScriptHost;
#[cfg(all(
    target_arch = "wasm32",
    feature = "acacia-rendering",
    feature = "internal-window",
    not(feature = "server")
))]
pub use web::{acacia_runtime_run_web, acacia_web_bridge_alloc, acacia_web_bridge_free};

#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "scripting-rs"),
    all(
        feature = "scripting",
        any(
            not(target_arch = "wasm32"),
            all(
                target_arch = "wasm32",
                feature = "acacia-rendering",
                feature = "internal-window",
                not(feature = "server")
            )
        )
    )
))]
fn route_pending_scripts(world: &mut acacia_ecs::World) -> Result<(), PendingScriptRoutingError> {
    // Native Rust scripts only stage names the compiled-in registry already
    // owns, so a failure here is never a missing script: it is a mis-ordered
    // boot (the blob column is not registered yet) or a payload the script's own
    // deserializer rejected. Both stay fatal.
    #[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
    rust_scripts::route_pending_native_scripts(world).map_err(PendingScriptRoutingError::Fatal)?;

    #[cfg(all(
        feature = "scripting",
        any(
            not(target_arch = "wasm32"),
            all(
                target_arch = "wasm32",
                feature = "acacia-rendering",
                feature = "internal-window",
                not(feature = "server")
            )
        )
    ))]
    {
        let report = pending_scripts::attach_pending_managed_scripts_report(world);
        if report.failed > 0 {
            let details = if report.failed_details.is_empty() {
                report.attempted_names.join(", ")
            } else {
                report.failed_details.join("; ")
            };
            let detail = format!(
                "failed to attach {}/{} authored managed scripts: {details}",
                report.failed, report.attempted
            );
            // Only a batch whose every failure was a script the managed host
            // has no factory for is recoverable; one integrity failure among
            // them makes the whole pass fatal.
            return Err(if report.failed == report.missing_scripts {
                PendingScriptRoutingError::Unroutable(detail)
            } else {
                PendingScriptRoutingError::Fatal(detail)
            });
        }
    }

    pending_script_diagnostics::reject_unrouted_script_fields(world)
        .map_err(PendingScriptRoutingError::Unroutable)
}

pub fn build_app() -> App {
    assemble_app(
        #[cfg(all(not(target_arch = "wasm32"), feature = "project-tests"))]
        None,
        #[cfg(all(not(target_arch = "wasm32"), feature = "project-tests"))]
        None,
    )
}

#[cfg(all(not(target_arch = "wasm32"), feature = "project-tests"))]
pub fn build_test_app(
    options: TestAppOptions,
    before_script_attach: impl FnOnce(&mut App, &PlayerBootInfo) -> Result<(), String>,
) -> Result<App, AppPreparationError> {
    prepare_app_for_execution(assemble_app(
        Some(Box::new(before_script_attach)),
        Some(&options),
    ))
}

fn assemble_app(
    #[cfg(all(not(target_arch = "wasm32"), feature = "project-tests"))]
    before_script_attach: Option<project_boot::PlayerBootHook<'_>>,
    #[cfg(all(not(target_arch = "wasm32"), feature = "project-tests"))] options: Option<
        &TestAppOptions,
    >,
) -> App {
    #[cfg(feature = "scripting")]
    retain_managed_pinvoke_exports();
    let mut app = App::new();
    #[cfg(all(not(target_arch = "wasm32"), feature = "project-tests"))]
    if options.is_some_and(|options| !options.user_root.is_absolute()) {
        StartupFailure::record(&mut app, "Player test user directory must be absolute");
        return app;
    }
    #[cfg(not(feature = "server"))]
    app.add_plugins(DefaultPlugins);
    #[cfg(feature = "server")]
    app.add_plugins(ServerPlugins);
    #[cfg(feature = "server")]
    world_boot::install_server_node_load_policy(&mut app);
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some((data_dir, config)) = project_boot::load_project(&mut app) {
            #[cfg(feature = "project-tests")]
            let config = {
                let mut config = config;
                if let Some(policy) = options.and_then(|options| options.software_adapter) {
                    config.graphics.software_adapter = policy;
                }
                config
            };
            // Resolve packages before assembling render plugins so a 2D-only
            // project can skip the 3D material pipelines entirely.
            // Those pipelines bind up to 6 descriptor sets, exceeding the
            // `maxBoundDescriptorSets` minimum of 4 that mobile Vulkan -- and
            // the Android emulator's SwiftShader device -- enforce. Mirrors
            // the 2D-only branch of `build_web_app`.
            plugins::add_platform_plugins_for_config(&mut app, &config);
            project_boot::boot_project(
                &mut app,
                &data_dir,
                config,
                #[cfg(feature = "project-tests")]
                before_script_attach,
                #[cfg(feature = "project-tests")]
                options,
            );
        }
    }
    #[cfg(target_arch = "wasm32")]
    add_platform_plugins(&mut app);
    app
}

#[cfg(not(target_arch = "wasm32"))]
fn prepare_app_for_execution(mut app: App) -> Result<App, AppPreparationError> {
    let failure = app
        .world
        .get_resource::<StartupFailure>()
        .map(|failure| failure.clone());
    if let Some(failure) = failure {
        return match app.shutdown() {
            Ok(()) => Err(AppPreparationError::Startup(failure)),
            Err(shutdown) => Err(AppPreparationError::StartupAndShutdown {
                startup: failure,
                shutdown,
            }),
        };
    }
    Ok(app)
}

#[cfg(not(target_arch = "wasm32"))]
struct HeadlessAppOwner(Option<App>);

#[cfg(not(target_arch = "wasm32"))]
impl HeadlessAppOwner {
    fn new(app: App) -> Self {
        Self(Some(app))
    }

    fn app_mut(&mut self) -> &mut App {
        self.0
            .as_mut()
            .expect("headless app ownership was consumed")
    }

    fn shutdown(mut self) -> Result<(), ShutdownFailure> {
        let Some(mut app) = self.0.take() else {
            return Ok(());
        };
        app.shutdown()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for HeadlessAppOwner {
    fn drop(&mut self) {
        if let Some(mut app) = self.0.take() {
            if let Err(error) = app.shutdown() {
                tracing::error!("headless app shutdown failed during drop: {error}");
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn with_headless_shutdown<R>(
    app: App,
    operation: impl FnOnce(&mut App) -> R,
) -> Result<R, ShutdownFailure> {
    let mut owner = HeadlessAppOwner::new(app);
    let result = operation(owner.app_mut());
    owner.shutdown()?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_headless_app_once(app: App) -> Result<i32, ShutdownFailure> {
    let exit = app.world.resource::<AppExit>().clone();
    with_headless_shutdown(app, App::run_once)?;
    Ok(exit.exit_code().unwrap_or(0))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run_headless_once() -> Result<i32, HeadlessRunError> {
    let app = prepare_app_for_execution(build_app()).map_err(HeadlessRunError::from)?;
    run_headless_app_once(app).map_err(HeadlessRunError::Shutdown)
}

#[cfg(all(not(target_arch = "wasm32"), feature = "server"))]
pub fn run_server() -> Result<i32, String> {
    init_logging();
    let report = server_loop::run(build_app()).map_err(|error| error.to_string())?;
    tracing::info!(
        ticks = report.ticks,
        dropped_ticks = report.dropped_ticks,
        exit_code = report.exit_code,
        "dedicated server stopped"
    );
    Ok(report.exit_code)
}

#[cfg(target_arch = "wasm32")]
fn add_platform_plugins(app: &mut App) {
    let config = RuntimeConfig::default_3d();
    plugins::add_platform_plugins_for_config(app, &config);
    plugins::base::start_audio_output(app, &config);
}

#[cfg(all(not(target_arch = "wasm32"), feature = "internal-window"))]
#[derive(Debug, thiserror::Error)]
pub enum NativeRunError {
    #[error("startup failed: {0}")]
    Startup(#[source] StartupFailure),
    #[error("startup failed: {startup}; shutdown also failed: {shutdown}")]
    StartupAndShutdown {
        #[source]
        startup: StartupFailure,
        shutdown: ShutdownFailure,
    },
    #[error("window runtime failed: {0}")]
    Winit(#[source] acacia_winit::WinitError),
}

#[cfg(all(not(target_arch = "wasm32"), feature = "internal-window"))]
impl From<AppPreparationError> for NativeRunError {
    fn from(error: AppPreparationError) -> Self {
        match error {
            AppPreparationError::Startup(startup) => Self::Startup(startup),
            AppPreparationError::StartupAndShutdown { startup, shutdown } => {
                Self::StartupAndShutdown { startup, shutdown }
            }
        }
    }
}

#[cfg(all(not(target_arch = "wasm32"), feature = "internal-window"))]
pub fn run_native() -> Result<i32, NativeRunError> {
    init_logging();
    let app = prepare_app_for_execution(build_app()).map_err(NativeRunError::from)?;
    let exit = app.world.resource::<AppExit>().clone();
    acacia_winit::run_winit(app).map_err(NativeRunError::Winit)?;
    Ok(exit.exit_code().unwrap_or(0))
}

#[no_mangle]
#[cfg(not(target_arch = "wasm32"))]
pub extern "C" fn acacia_runtime_entry() -> i32 {
    init_logging();
    match run_headless_once() {
        Ok(exit_code) => exit_code,
        Err(error) => {
            tracing::error!("acacia runtime failed: {error}");
            -1
        }
    }
}

#[cfg(all(
    not(target_os = "android"),
    not(target_arch = "wasm32"),
    feature = "internal-window"
))]
#[no_mangle]
pub extern "C" fn acacia_runtime_run_native() -> i32 {
    match run_native() {
        Ok(exit_code) => exit_code,
        Err(error) => {
            tracing::error!("acacia runtime failed: {error}");
            -1
        }
    }
}

#[cfg(all(target_os = "android", feature = "internal-window"))]
#[no_mangle]
fn android_main(android_app: acacia_winit::AndroidApp) {
    init_logging();
    android::prepare_temp_dir(&android_app);
    // Extract APK-bundled assets to internal storage and point
    // `ACACIA_DATA_DIR` at them before `build_app()` boots the project, since
    // boot reads asset data and managed scripts from that directory.
    android::prepare_assets(&android_app);
    let app = match prepare_app_for_execution(build_app()) {
        Ok(app) => app,
        Err(error) => {
            tracing::error!("acacia runtime failed: {error}");
            return;
        }
    };
    if let Err(err) = acacia_winit::run_android(app, android_app) {
        tracing::error!("acacia runtime failed: {err}");
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/mod.rs"]
mod tests;
