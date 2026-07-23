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
#[cfg(not(target_arch = "wasm32"))]
use acacia_app::{AppExit, ShutdownFailure};
use acacia_ecs::Resource;
use std::fmt;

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

mod asset_data;
mod config;
#[cfg(feature = "scripting")]
mod coreclr_host;
mod error;
mod ffi_exports;
#[cfg(all(feature = "acacia-render", not(feature = "server")))]
mod graphics;
mod logging;
#[cfg(any(
    not(target_arch = "wasm32"),
    all(
        target_arch = "wasm32",
        feature = "scripting",
        feature = "acacia-render",
        feature = "internal-window",
        not(feature = "server")
    )
))]
mod managed_scripts;
#[cfg(all(
    feature = "scripting",
    any(
        not(target_arch = "wasm32"),
        all(
            target_arch = "wasm32",
            feature = "acacia-render",
            feature = "internal-window",
            not(feature = "server")
        )
    )
))]
mod pending_scripts;
#[cfg(feature = "acacia-storage")]
mod persistence;
mod plugins;
#[cfg(not(target_arch = "wasm32"))]
mod project_boot;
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
        feature = "acacia-render",
        feature = "internal-window",
        not(feature = "server")
    )
))]
mod web_settings;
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

pub(crate) use config::RuntimeConfig;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub use coreclr_host::{shared_coreclr_engine_bridge_dll, shared_coreclr_host};
pub(crate) use error::RuntimeError;
#[cfg(feature = "scripting")]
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

impl fmt::Display for StartupFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.summary())
    }
}

impl std::error::Error for StartupFailure {}

impl Resource for StartupFailure {}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
enum AppPreparationError {
    Startup(StartupFailure),
    StartupAndShutdown {
        startup: StartupFailure,
        shutdown: ShutdownFailure,
    },
}

#[cfg(not(target_arch = "wasm32"))]
impl fmt::Display for AppPreparationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Startup(error) => write!(formatter, "startup failed: {error}"),
            Self::StartupAndShutdown { startup, shutdown } => write!(
                formatter,
                "startup failed: {startup}; shutdown also failed: {shutdown}"
            ),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::error::Error for AppPreparationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Startup(error) | Self::StartupAndShutdown { startup: error, .. } => Some(error),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub enum HeadlessRunError {
    Startup(StartupFailure),
    Shutdown(ShutdownFailure),
    StartupAndShutdown {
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

#[cfg(not(target_arch = "wasm32"))]
impl fmt::Display for HeadlessRunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Startup(error) => write!(formatter, "startup failed: {error}"),
            Self::Shutdown(error) => write!(formatter, "shutdown failed: {error}"),
            Self::StartupAndShutdown { startup, shutdown } => write!(
                formatter,
                "startup failed: {startup}; shutdown also failed: {shutdown}"
            ),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::error::Error for HeadlessRunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Startup(error) | Self::StartupAndShutdown { startup: error, .. } => Some(error),
            Self::Shutdown(error) => Some(error),
        }
    }
}
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub use managed_scripts::{
    abort_managed_play, managed_play_is_loaded, reload_managed_play, setup_managed_play,
    teardown_managed_play, ManagedPlayScriptReloadMode, ManagedPlayScriptReloadReport,
};
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
pub use rust_scripts::NativeScriptHost;
#[cfg(all(
    target_arch = "wasm32",
    feature = "acacia-render",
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
                feature = "acacia-render",
                feature = "internal-window",
                not(feature = "server")
            )
        )
    )
))]
struct PendingScriptAttachPass;

#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "scripting-rs"),
    all(
        feature = "scripting",
        any(
            not(target_arch = "wasm32"),
            all(
                target_arch = "wasm32",
                feature = "acacia-render",
                feature = "internal-window",
                not(feature = "server")
            )
        )
    )
))]
pub fn install_pending_script_attach_pass(app: &mut App) {
    if app.schedule.insert_marker::<PendingScriptAttachPass>() {
        app.add_exclusive_system(acacia_ecs::Phase::PostRender, |world| {
            if let Err(error) = route_pending_scripts(world) {
                panic!("{error}");
            }
        });
    }
}

#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "scripting-rs"),
    all(
        feature = "scripting",
        any(
            not(target_arch = "wasm32"),
            all(
                target_arch = "wasm32",
                feature = "acacia-render",
                feature = "internal-window",
                not(feature = "server")
            )
        )
    )
))]
fn route_pending_scripts(world: &mut acacia_ecs::World) -> Result<(), String> {
    #[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
    rust_scripts::route_pending_native_scripts(world)?;

    #[cfg(all(
        feature = "scripting",
        any(
            not(target_arch = "wasm32"),
            all(
                target_arch = "wasm32",
                feature = "acacia-render",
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
            return Err(format!(
                "failed to attach {}/{} authored managed scripts: {details}",
                report.failed, report.attempted
            ));
        }
    }

    reject_unrouted_script_fields(world)
}

#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "scripting-rs"),
    all(
        feature = "scripting",
        any(
            not(target_arch = "wasm32"),
            all(
                target_arch = "wasm32",
                feature = "acacia-render",
                feature = "internal-window",
                not(feature = "server")
            )
        )
    )
))]
fn reject_unrouted_script_fields(world: &acacia_ecs::World) -> Result<(), String> {
    let component_id =
        acacia_core::ComponentTypeId::of::<acacia_scripting_core::PendingScriptFields>();
    let owners = world.get_resource::<acacia_scripting_core::ScriptReferenceFieldRegistry>();
    let mut failures = Vec::new();
    for (entity, ptr) in world.iter_component_by_id(component_id) {
        // SAFETY: this column id is the concrete `PendingScriptFields` type id.
        let pending = unsafe { &*(ptr as *const acacia_scripting_core::PendingScriptFields) };
        let node = world
            .get_entity_id(entity)
            .map_or_else(|| format!("{entity:?}"), |id| id.to_string());
        for script_name in pending.scripts.keys() {
            let reason = if owners.is_some_and(|owners| owners.contains_script(script_name)) {
                "its selected script host did not consume it"
            } else {
                "no selected script host owns it"
            };
            failures.push(format!("{script_name} on node {node}: {reason}"));
        }
    }
    failures.sort();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "authored script fields remain after every selected script router: {}",
            failures.join("; ")
        ))
    }
}

pub fn build_app() -> App {
    #[cfg(feature = "scripting")]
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
        if let Some((data_dir, config)) = project_boot::load_project(&mut app) {
            // Resolve packages before assembling render plugins so a 2D-only
            // project can skip the 3D material pipelines entirely.
            // Those pipelines bind up to 6 descriptor sets, exceeding the
            // `maxBoundDescriptorSets` minimum of 4 that mobile Vulkan -- and
            // the Android emulator's SwiftShader device -- enforce. Mirrors
            // the 2D-only branch of `build_web_app`.
            plugins::add_platform_plugins_for_config(&mut app, &config);
            project_boot::boot_project(&mut app, &data_dir, config);
        }
    }
    #[cfg(target_arch = "wasm32")]
    add_platform_plugins(&mut app);
    app
}

#[cfg(not(target_arch = "wasm32"))]
fn prepare_app_for_execution(mut app: App) -> Result<App, AppPreparationError> {
    let failure = app.world.get_resource::<StartupFailure>().cloned();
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
}

#[cfg(all(not(target_arch = "wasm32"), feature = "internal-window"))]
#[derive(Debug)]
pub enum NativeRunError {
    Startup(StartupFailure),
    StartupAndShutdown {
        startup: StartupFailure,
        shutdown: ShutdownFailure,
    },
    Winit(acacia_winit::WinitError),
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
impl fmt::Display for NativeRunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Startup(error) => write!(formatter, "startup failed: {error}"),
            Self::StartupAndShutdown { startup, shutdown } => write!(
                formatter,
                "startup failed: {startup}; shutdown also failed: {shutdown}"
            ),
            Self::Winit(error) => write!(formatter, "window runtime failed: {error}"),
        }
    }
}

#[cfg(all(not(target_arch = "wasm32"), feature = "internal-window"))]
impl std::error::Error for NativeRunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Startup(error) | Self::StartupAndShutdown { startup: error, .. } => Some(error),
            Self::Winit(error) => Some(error),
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
    // Extract APK-bundled assets to internal storage and point
    // `ACACIA_DATA_DIR` at them before `build_app()` boots the project, since
    // boot reads asset data and managed scripts from that directory.
    acacia_winit::prepare_android_assets(&android_app);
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
mod tests;
