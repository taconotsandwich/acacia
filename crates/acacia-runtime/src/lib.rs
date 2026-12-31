use acacia_app::App;
#[cfg(not(target_arch = "wasm32"))]
use acacia_app::{AppExit, ShutdownError};
use acacia_ecs::Resource;
pub use acacia_engine_identity::{EngineBuildIdentity, compiled as engine_identity};

// Generated FFI-export retention: defines `retain_generated_ffi_exports()`,
// which references every API-described `#[unsafe(no_mangle)]` export so the linker
// keeps it available for managed P/Invoke resolution. Regenerate with
// acacia-bindgen (see emit_rust_ffi_retain).
#[cfg(feature = "scripting")]
include!("../../../bindings/output/ffi_retain.rs");

#[cfg(target_os = "android")]
pub mod android;
#[cfg(all(not(target_arch = "wasm32"), feature = "application"))]
#[doc(hidden)]
pub mod __private {
    pub use linkme;
}
#[cfg(all(not(target_arch = "wasm32"), feature = "application"))]
pub mod application;
mod asset_data;
mod boot;
#[cfg(all(feature = "acacia-compute", feature = "acacia-rendering", not(feature = "server")))]
pub mod compute_bridge;
mod config;
#[cfg(feature = "scripting")]
mod coreclr_host;
#[cfg(all(
    feature = "acacia-input",
    feature = "acacia-window",
    feature = "acacia-rendering",
    not(feature = "server")
))]
mod cursor_picture;
mod error;
mod ffi_exports;
#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
mod graphics;
mod graphics_backend_override;
#[cfg(all(feature = "acacia-window", feature = "acacia-rendering", not(feature = "server")))]
mod window_icon;
pub use graphics_backend_override::{GraphicsBackendOverrideError, graphics_backend_override};
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
mod headless_loop;
#[cfg(all(
    feature = "remote-inspection",
    any(
        not(target_arch = "wasm32"),
        all(feature = "acacia-rendering", feature = "internal-window", not(feature = "server"))
    )
))]
mod inspect_remote;
#[cfg(all(feature = "remote-inspection", not(target_arch = "wasm32")))]
pub use inspect_remote::RemoteInspectionPlugin;
#[cfg(any(
    not(target_arch = "wasm32"),
    all(
        target_arch = "wasm32",
        feature = "acacia-rendering",
        feature = "internal-window",
        not(feature = "server")
    )
))]
mod launch;
#[cfg(not(target_arch = "wasm32"))]
pub use launch::{launch_values, player_output};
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
mod offscreen_screen;
#[cfg(feature = "scripting")]
pub mod package_ffi;
#[cfg(any(feature = "scripting", all(not(target_arch = "wasm32"), feature = "scripting-rs")))]
mod scene_assets;
pub use offscreen_screen::{OffscreenScreen, OffscreenScreenPlugin, apply_window_settings, set_offscreen_screen};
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
#[cfg(all(feature = "acacia-persistence", not(target_arch = "wasm32")))]
pub use persistence::PlayerPersistence;
#[cfg(all(feature = "acacia-persistence", feature = "scripting-rs"))]
pub use persistence::{register_script_persistence_seam, script_persistence_seam};
mod player_composition;
#[cfg(not(target_arch = "wasm32"))]
pub use player_composition::PlayerComposition;
pub use player_composition::{PlayerCompositionError, PlayerGraphics, PlayerOutput};
mod plugins;
pub use boot::AppBootInfo;
#[cfg(all(not(target_arch = "wasm32"), feature = "project-tests"))]
pub use boot::build_test_app;
#[cfg(not(target_arch = "wasm32"))]
pub use boot::{AppBoot, build_app};
#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
pub use plugins::render::render_feature_registry;
#[cfg(not(target_arch = "wasm32"))]
mod project_boot;
#[cfg(feature = "project-tests")]
mod test_boot;
#[cfg(all(feature = "test-fixtures", feature = "scripting"))]
mod test_world;
#[cfg(feature = "project-tests")]
pub use test_boot::{TestAppMode, TestAppOptions};
mod project_time;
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
// The web boot steps that hold no browser state; the host test build compiles
// them too.
#[cfg(any(
    test,
    all(
        target_arch = "wasm32",
        feature = "acacia-rendering",
        feature = "internal-window",
        not(feature = "server")
    )
))]
mod web_boot;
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
pub use web::testing::{WebTestApp, build_web_test_app};
mod world_boot;

pub(crate) use config::RuntimeConfig;
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
pub use coreclr_host::{shared_coreclr_engine_bridge_dll, shared_coreclr_host, shared_coreclr_host_with_hostfxr};
pub(crate) use error::RuntimeError;
#[cfg(feature = "scripting")]
pub use ffi_exports::retain_managed_pinvoke_exports;
pub use logging::init_logging;
#[cfg(all(feature = "scripting", feature = "project-tests"))]
pub use managed_scripts::{ManagedTestDispatchError, dispatch_managed_test, managed_test_host_loaded};
pub use project_time::{FixedTimestepConfigError, apply_controlled_clock, configure_fixed_timestep};

#[derive(Clone, Debug, Default)]
pub struct StartupError {
    errors: Vec<String>,
    source: Option<std::sync::Arc<dyn std::error::Error + Send + Sync>>,
}

impl PartialEq for StartupError {
    fn eq(&self, other: &Self) -> bool {
        self.errors == other.errors
    }
}

impl Eq for StartupError {}

impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.errors.join("; "))
    }
}

impl std::error::Error for StartupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|error| error as &(dyn std::error::Error + 'static))
    }
}

impl StartupError {
    pub fn new(error: impl Into<String>) -> Self {
        Self {
            errors: vec![error.into()],
            source: None,
        }
    }

    #[cfg(all(target_arch = "wasm32", feature = "project-tests"))]
    pub(crate) fn with_source(error: impl Into<String>, source: Box<dyn std::error::Error + Send + Sync>) -> Self {
        Self {
            errors: vec![error.into()],
            source: Some(std::sync::Arc::from(source)),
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

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn record_error(
        app: &mut App,
        message: impl Into<String>,
        source: Box<dyn std::error::Error + Send + Sync>,
    ) {
        let message = message.into();
        tracing::error!("{message}");
        if app.world.get_resource::<Self>().is_none() {
            app.world.insert_resource(Self::default());
        }
        let mut failure = app.world.resource_mut::<Self>();
        failure.errors.push(message);
        if failure.source.is_none() {
            failure.source = Some(std::sync::Arc::from(source));
        }
    }
}

impl Resource for StartupError {}

#[derive(Debug, thiserror::Error)]
pub enum AppPreparationError {
    #[error("startup failed: {0}")]
    Startup(#[source] StartupError),
    #[error("startup failed: {startup}; shutdown also failed: {shutdown}")]
    StartupAndShutdown {
        #[source]
        startup: StartupError,
        shutdown: acacia_app::ShutdownError,
    },
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, thiserror::Error)]
pub enum HeadlessRunError {
    #[error("startup failed: {0}")]
    Startup(#[source] StartupError),
    #[error("shutdown failed: {0}")]
    Shutdown(#[source] ShutdownError),
    #[error("startup failed: {startup}; shutdown also failed: {shutdown}")]
    StartupAndShutdown {
        #[source]
        startup: StartupError,
        shutdown: ShutdownError,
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
    InputHandlerInfo, ManagedInputHandlersError, ManagedPlayError, ManagedPlayOwnerError, ManagedPlayReloadError,
    ManagedPlayScriptReloadReport, ManagedPlayShutdownError, ManagedScriptDetachError, abort_managed_play,
    attach_managed_play, load_managed_play, managed_input_handlers, managed_play_is_loaded, reload_managed_play,
    reload_managed_play_with, teardown_managed_play,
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
pub(crate) use pending_script_diagnostics::{PendingScriptRoutingError, absorb_unroutable_scripts};
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
pub use rust_scripts::{NativeScriptHost, NativeScriptHostError};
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
    rust_scripts::route_pending_native_scripts(world)
        .map_err(|error| PendingScriptRoutingError::Fatal(error.to_string()))?;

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
        if let Some(failure) = report.failure() {
            return Err(PendingScriptRoutingError::Fatal(failure));
        }
        if let Some(waiting) = report.waiting_diagnostic() {
            return Err(PendingScriptRoutingError::Unroutable(waiting));
        }
    }

    pending_script_diagnostics::reject_unrouted_script_fields(world).map_err(PendingScriptRoutingError::Unroutable)
}

#[cfg(not(target_arch = "wasm32"))]
fn prepare_app_for_execution(mut app: App) -> Result<App, AppPreparationError> {
    let failure = app.world.get_resource::<StartupError>().map(|failure| failure.clone());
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
        self.0.as_mut().expect("headless app ownership was consumed")
    }

    fn shutdown(mut self) -> Result<(), ShutdownError> {
        let Some(mut app) = self.0.take() else {
            return Ok(());
        };
        app.shutdown()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for HeadlessAppOwner {
    fn drop(&mut self) {
        if let Some(mut app) = self.0.take()
            && let Err(error) = app.shutdown()
        {
            tracing::error!("headless app shutdown failed during drop: {error}");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn with_headless_shutdown<R>(app: App, operation: impl FnOnce(&mut App) -> R) -> Result<R, ShutdownError> {
    let mut owner = HeadlessAppOwner::new(app);
    let result = operation(owner.app_mut());
    owner.shutdown()?;
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_headless_app_once(app: App) -> Result<i32, ShutdownError> {
    let exit = app.world.resource::<AppExit>().clone();
    with_headless_shutdown(app, App::run_once)?;
    Ok(exit.exit_code().unwrap_or(0))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run_headless_once(boot: AppBoot<'_>) -> Result<i32, HeadlessRunError> {
    let app = build_app(boot).map_err(HeadlessRunError::from)?;
    run_headless_app_once(app).map_err(HeadlessRunError::Shutdown)
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub use headless_loop::HeadlessLoopError;

#[cfg(all(
    not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")),
    feature = "server"
))]
#[derive(Debug, thiserror::Error)]
pub enum ServerRunError {
    #[error("startup failed: {0}")]
    Startup(#[source] StartupError),
    #[error("startup failed: {startup}; shutdown also failed: {shutdown}")]
    StartupAndShutdown {
        #[source]
        startup: StartupError,
        shutdown: ShutdownError,
    },
    #[error("{0}")]
    Loop(#[from] HeadlessLoopError),
}

#[cfg(all(
    not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")),
    feature = "server"
))]
impl From<AppPreparationError> for ServerRunError {
    fn from(error: AppPreparationError) -> Self {
        match error {
            AppPreparationError::Startup(startup) => Self::Startup(startup),
            AppPreparationError::StartupAndShutdown { startup, shutdown } => {
                Self::StartupAndShutdown { startup, shutdown }
            }
        }
    }
}

#[cfg(all(
    not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")),
    feature = "server"
))]
pub fn run_server(boot: AppBoot<'_>) -> Result<i32, ServerRunError> {
    init_logging();
    let app = build_app(boot).map_err(ServerRunError::from)?;
    Ok(headless_loop::run(app)?)
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, thiserror::Error)]
pub enum NativeRunError {
    #[error("startup failed: {0}")]
    Startup(#[source] StartupError),
    #[error("startup failed: {startup}; shutdown also failed: {shutdown}")]
    StartupAndShutdown {
        #[source]
        startup: StartupError,
        shutdown: ShutdownError,
    },
    #[error("shutdown failed: {0}")]
    Shutdown(#[source] ShutdownError),
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    #[error("{0}")]
    Loop(#[from] HeadlessLoopError),
    #[cfg(feature = "internal-window")]
    #[error("window runtime failed: {0}")]
    Winit(#[source] acacia_winit::WinitError),
}

#[cfg(not(target_arch = "wasm32"))]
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

/// Run a client until its game or the user ends it: in the window it opens,
/// or without one when the launch value `instance.view` is `headless`. A
/// client built without the window backend has nothing to keep it open, so it
/// runs one frame unless it is started headless.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_native(boot: AppBoot<'_>) -> Result<i32, NativeRunError> {
    init_logging();
    let app = build_app(boot).map_err(NativeRunError::from)?;
    #[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
    if launch::is_headless(&app.world.resource::<acacia_app::LaunchValues>()) {
        return Ok(headless_loop::run(app)?);
    }
    #[cfg(feature = "internal-window")]
    {
        let exit = app.world.resource::<AppExit>().clone();
        acacia_winit::run_winit(app).map_err(NativeRunError::Winit)?;
        Ok(exit.exit_code().unwrap_or(0))
    }
    #[cfg(not(feature = "internal-window"))]
    run_headless_app_once(app).map_err(NativeRunError::Shutdown)
}

/// Run `run` with the launch values of this process, for the C entry points
/// below: the one place this library reads its environment and command line.
#[cfg(not(target_arch = "wasm32"))]
fn run_process<E: std::error::Error + 'static>(run: impl FnOnce(AppBoot<'_>) -> Result<i32, E>) -> i32 {
    init_logging();
    let result = launch_values(std::env::vars_os(), std::env::args_os())
        .map_err(Box::<dyn std::error::Error>::from)
        .and_then(|values| Ok(run(AppBoot::default().launch_values(values))?));
    match result {
        Ok(exit_code) => exit_code,
        Err(error) => {
            tracing::error!("acacia runtime failed: {error}");
            -1
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[cfg(not(target_arch = "wasm32"))]
pub extern "C" fn acacia_runtime_entry() -> i32 {
    acacia_ffi_abi::guard(|| run_process(run_headless_once))
}

#[cfg(all(not(target_os = "android"), not(target_arch = "wasm32"), feature = "internal-window"))]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_run_native() -> i32 {
    acacia_ffi_abi::guard(|| run_process(run_native))
}

#[cfg(all(target_os = "android", feature = "internal-window"))]
#[unsafe(no_mangle)]
fn android_main(android_app: acacia_winit::AndroidApp) {
    init_logging();
    android::prepare_temp_dir(&android_app);
    // The audio input asks for the microphone permission through the
    // activity, which android-activity keeps behind this pointer for the
    // whole run.
    #[cfg(feature = "acacia-audio")]
    // SAFETY: both pointers belong to the `AndroidApp` of this run, which
    // keeps them valid until `android_main` returns.
    unsafe {
        acacia_audio::set_android_activity(android_app.vm_as_ptr(), android_app.activity_as_ptr());
    }
    // Extract APK-bundled assets to internal storage before `build_app` boots
    // the project, since boot reads asset data and managed scripts from there.
    let values = android::launch_values(&android_app, std::env::vars_os());
    let boot = match android::prepare_assets(&android_app, &values) {
        Some(data_dir) => AppBoot::at(data_dir),
        None => AppBoot::default(),
    };
    let app = match build_app(boot.launch_values(values)) {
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

#[cfg(feature = "profiler")]
pub fn profiler_frame_count(world: &acacia_ecs::World) -> usize {
    world
        .get_resource::<acacia_app::ProfilerStateRes>()
        .map_or(0, |state| state.0.len())
}

/// Rust `#[project_settings("key")]` claims wired into `world` by
/// [`NativeScriptHost::wire`], or empty when no native Rust scripts were wired.
pub(crate) fn runtime_native_project_settings_claims(
    _world: &acacia_ecs::World,
) -> Vec<acacia_app::RustProjectSettingsClaim<'static>> {
    #[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
    {
        _world
            .get_resource::<rust_scripts::NativeProjectSettingsClaims>()
            .map(|claims| claims.0.clone())
            .unwrap_or_default()
    }
    #[cfg(not(all(not(target_arch = "wasm32"), feature = "scripting-rs")))]
    {
        Vec::new()
    }
}

/// Validate all wired C# `[ProjectSettings]` and Rust `#[project_settings]`
/// claims and finalize every deferred `settings/project/*.acaciadata` file in
/// `PendingProjectSettings` into `ProjectSettingsTables`.
pub fn finalize_runtime_project_settings(world: &mut acacia_ecs::World) -> acacia_app::SettingsLoadReport {
    #[cfg(feature = "scripting")]
    let managed_owned: Vec<(String, String)> = world
        .get_resource::<acacia_scripting_core::data_store::DataAssetStore>()
        .map(|store| {
            store
                .project_settings_claims()
                .map(|(key, type_name)| (key.to_owned(), type_name.to_owned()))
                .collect()
        })
        .unwrap_or_default();
    #[cfg(not(feature = "scripting"))]
    let managed_owned: Vec<(String, String)> = Vec::new();

    let native = runtime_native_project_settings_claims(world);
    let claims = acacia_app::ProjectSettingsClaims {
        managed: managed_owned
            .iter()
            .map(|(key, type_name)| (key.as_str(), type_name.as_str()))
            .collect(),
        native,
    };
    acacia_app::finalize_project_settings(world, &claims)
}

/// Keep the runtime's C and WebAssembly entry points and managed P/Invoke
/// exports reachable from `acacia-runtime-cdylib`.
pub fn retain_cdylib_exports() {
    #[cfg(feature = "scripting")]
    retain_managed_pinvoke_exports();
    #[cfg(not(target_arch = "wasm32"))]
    std::hint::black_box(acacia_runtime_entry as *const () as usize);
    #[cfg(all(not(target_os = "android"), not(target_arch = "wasm32"), feature = "internal-window"))]
    std::hint::black_box(acacia_runtime_run_native as *const () as usize);
    #[cfg(all(target_os = "android", feature = "internal-window"))]
    std::hint::black_box(android_main as *const () as usize);
    #[cfg(all(
        target_arch = "wasm32",
        feature = "acacia-rendering",
        feature = "internal-window",
        not(feature = "server")
    ))]
    {
        std::hint::black_box(acacia_runtime_run_web as *const () as usize);
        std::hint::black_box(acacia_web_bridge_alloc as *const () as usize);
        std::hint::black_box(acacia_web_bridge_free as *const () as usize);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/mod.rs"]
mod tests;
