//! Live-engine play backend for the headless editor.
//!
//! Implements [`acacia_editor_play::PlayModeBackend`] by owning a windowless
//! [`acacia_app::App`]. Loading a world, ticking frames, and reading state back
//! all run against a real ECS world, so an agent driving the editor host can
//! verify that edits actually behave at runtime — not just that they were
//! recorded. It can additionally render a world to an image offscreen
//! ([`render_frame`](PlayModeBackend::render_frame)) — a headless "screenshot",
//! no window required — so an agent can *see* what it is building.
//!
//! Packages install through the player's composition. Built C# scripts load
//! into a fresh collectible managed context, which is released on Stop.

use std::path::Path;

use acacia_app::App;
use acacia_asset::RuntimeRole;
#[cfg(test)]
use acacia_editor_play::PlayModeBackend;
use acacia_editor_play::{PlayError, PlayViewport, PresentTarget, SharedFrameSlots};
#[cfg(test)]
use acacia_node::{NodeFile, save_world_node};
use acacia_paths::AcaciaPaths;

mod app_stack;
mod backend;
pub mod camera_status;
mod clock;
#[cfg(feature = "editor-project-tests")]
pub mod editor_capture;
mod enter;
mod failed_loads;
mod host_inspection;
pub mod imported_assets;
mod launch_values;
mod live_world;
mod logs;
// In-process plugin loading: the only path that needs the script ABI.
#[cfg(feature = "native-play")]
mod native_play;
pub mod nav_mesh;
mod node_hierarchy;
mod offscreen_render;
pub mod play_setup;
mod play_start;
pub mod play_ui;
pub mod presenter;
mod project_config;
mod script_command;
mod script_reload;
pub mod session;
pub mod session_extension;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(feature = "project-tests")]
mod testing;
mod world_node;

pub use acacia_script_cs::hosting::bridge::enable_modifiable_assemblies;
pub use clock::ControlledClock;
pub use play_start::PlayStart;
use session::{CleanupPendingSession, OwnedApp, OwnedAppFinishError, PlaySession, ScriptingState};

/// An [`acacia_editor_play::PlayModeBackend`] backed by a live headless engine `App`.
pub struct RuntimePlayBackend {
    /// The engine packages the host that built this backend links, beside
    /// the ones this crate links itself. Play refuses a project that enables
    /// any other package with play child features.
    linked_packages: &'static [&'static str],
    /// Whether the host plays the game's client or its dedicated server. The
    /// engine packages and the scripts of a session follow it.
    role: RuntimeRole,
    session: Option<PlaySession>,
    user_paths: Option<AcaciaPaths>,
    cleanup_pending: Option<CleanupPendingSession>,
    controlled_clock: Option<ControlledClock>,
    #[cfg(feature = "project-tests")]
    test_session: Option<testing::TestSession>,
    #[cfg(feature = "project-tests")]
    test_offscreen: bool,
    #[cfg(feature = "project-tests")]
    test_host: Option<acacia_test::TestHost>,
    #[cfg(feature = "project-tests")]
    test_gpu_adapter: Option<acacia_test::TestGpuAdapter>,
    #[cfg(feature = "editor-project-tests")]
    test_editor_viewport: Option<std::rc::Weak<testing::CaptureCell>>,
    viewport: PlayViewport,
    /// Where play shows its frames. A session entered with it draws through
    /// the player's own plugin assembly; `exit` clears it.
    present: Option<PresentTarget>,
    /// The textures the editor shared for a ring that keeps its frames on the
    /// GPU, taken when the session presents into that ring; `exit` clears
    /// them.
    frame_slots: Option<SharedFrameSlots>,
    /// The providers the host added for every session. A session's registry
    /// adds those its own plugins register.
    host_inspection: Vec<host_inspection::HostProvider>,
}

impl std::fmt::Debug for RuntimePlayBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuntimePlayBackend")
            .field("active", &(self.session.is_some() || self.cleanup_pending.is_some()))
            .field("cleanup_pending", &self.cleanup_pending.is_some())
            .finish()
    }
}

impl RuntimePlayBackend {
    /// A backend for a host that links `linked_packages` and plays a game's
    /// client.
    pub fn new(linked_packages: &'static [&'static str]) -> Self {
        Self::with_role(linked_packages, RuntimeRole::Client)
    }

    /// A backend for a host that links `linked_packages` and plays a game's
    /// dedicated server: no window, graphics device, audio output or input
    /// device, and the scripts built for the server.
    pub fn new_server(linked_packages: &'static [&'static str]) -> Self {
        Self::with_role(linked_packages, RuntimeRole::Server)
    }

    fn with_role(linked_packages: &'static [&'static str], role: RuntimeRole) -> Self {
        #[cfg(test)]
        initialize_editor_registry();
        Self {
            linked_packages,
            role,
            session: None,
            user_paths: None,
            cleanup_pending: None,
            controlled_clock: None,
            #[cfg(feature = "project-tests")]
            test_session: None,
            #[cfg(feature = "project-tests")]
            test_offscreen: false,
            #[cfg(feature = "project-tests")]
            test_host: None,
            #[cfg(feature = "project-tests")]
            test_gpu_adapter: None,
            #[cfg(feature = "editor-project-tests")]
            test_editor_viewport: None,
            viewport: PlayViewport::default(),
            present: None,
            frame_slots: None,
            host_inspection: Vec::new(),
        }
    }

    /// Let sessions of this backend be inspected for `provider`'s domain.
    pub fn with_inspection_provider(mut self, provider: impl acacia_inspection::InspectionProvider + 'static) -> Self {
        self.host_inspection.push(host_inspection::HostProvider::new(provider));
        self
    }

    pub fn with_user_paths(mut self, paths: AcaciaPaths) -> Self {
        self.user_paths = Some(paths);
        self
    }

    /// The running play session, for a test that reads what its game holds.
    #[cfg(any(test, feature = "test-support"))]
    pub fn play_session(&self) -> Option<&PlaySession> {
        self.session.as_ref()
    }

    /// The running play session, for a test that changes what its game
    /// holds.
    #[cfg(any(test, feature = "test-support"))]
    pub fn play_session_mut(&mut self) -> Option<&mut PlaySession> {
        self.session.as_mut()
    }

    /// Drive frames from an explicit delta, preserving authored fixed settings
    /// unless the clock supplies a fixed-step override.
    ///
    /// This must be configured while play mode is inactive. Normal editor play
    /// remains wall-clock driven when no controlled timestep is installed.
    pub fn set_controlled_clock(&mut self, clock: ControlledClock) -> Result<(), PlayError> {
        self.ensure_drivable()?;
        if self.session.is_some() {
            return Err(PlayError::AlreadyActive);
        }
        clock
            .validate()
            .map_err(|error| PlayError::backend(error.to_string()))?;
        self.controlled_clock = Some(clock);
        Ok(())
    }

    #[must_use]
    pub const fn controlled_clock(&self) -> Option<ControlledClock> {
        self.controlled_clock
    }

    /// The world of the running session, for the tests of the packages a play
    /// child carries.
    #[cfg(feature = "test-support")]
    pub fn session_world(&self) -> Option<&acacia_ecs::World> {
        self.session.as_ref().map(|session| &session.app.world)
    }

    /// The world of the running session to change, for the tests of the
    /// packages a play child carries.
    #[cfg(feature = "test-support")]
    pub fn session_world_mut(&mut self) -> Option<&mut acacia_ecs::World> {
        self.session.as_mut().map(|session| &mut session.app.world)
    }

    /// The screen the game sees in place of a window. A session presenting
    /// into the Game View's ring sees the ring's size and scale, which only a
    /// new present target changes; its focus follows `set_viewport` either way.
    fn game_screen(&self) -> acacia_runtime::OffscreenScreen {
        let (width, height, scale_factor) = match &self.present {
            Some(present) => (present.descriptor.width(), present.descriptor.height(), present.scale),
            None => (self.viewport.width, self.viewport.height, self.viewport.scale_factor),
        };
        acacia_runtime::OffscreenScreen {
            width: width.max(1),
            height: height.max(1),
            scale_factor,
            focused: self.viewport.focused,
        }
    }

    /// Report the screen the game sees to the running session, if any. A
    /// headless game keeps the window its own settings gave it.
    fn sync_game_screen(&mut self) {
        let screen = self.game_screen();
        if let Some(session) = self.session.as_mut().filter(|session| !session.headless) {
            acacia_runtime::set_offscreen_screen(&mut session.app.world, screen);
        }
    }

    fn ensure_drivable(&self) -> Result<(), PlayError> {
        if let Some(pending) = self.cleanup_pending.as_ref() {
            return Err(PlayError::backend(format!(
                "the previous play session is faulted and cleanup is pending: {}",
                pending.error
            )));
        }
        Ok(())
    }

    fn retain_cleanup_failure(&mut self, app: OwnedApp, scripts_loaded: bool, error: String) -> PlayError {
        self.cleanup_pending = Some(CleanupPendingSession {
            app,
            error: error.clone(),
            scripts_loaded,
        });
        PlayError::backend(error)
    }

    fn handle_finish_failure(
        &mut self,
        app: OwnedApp,
        scripts_loaded: bool,
        context: String,
        error: OwnedAppFinishError,
    ) -> PlayError {
        match error {
            OwnedAppFinishError::ManagedCleanup(error) => self.retain_cleanup_failure(
                app,
                scripts_loaded,
                format!("{context}; managed play cleanup failed: {error}"),
            ),
            OwnedAppFinishError::Shutdown(error) => {
                PlayError::backend(format!("{context}; application shutdown failed: {error}"))
            }
        }
    }

    /// End the session a system panicked in, for the reason `error` gives.
    fn end_panicked_session(&mut self, error: String) -> PlayError {
        let Some(mut session) = self.session.take() else {
            return PlayError::backend(error);
        };
        let scripts_loaded = session.scripting.is_some();
        match session.app.finish() {
            Ok(()) => PlayError::backend(error),
            Err(finish_error) => self.handle_finish_failure(session.app, scripts_loaded, error, finish_error),
        }
    }

    fn finish_failed_enter(&mut self, mut app: OwnedApp, scripts_loaded: bool, enter_error: PlayError) -> PlayError {
        match app.finish() {
            Ok(()) => enter_error,
            Err(finish_error) => self.handle_finish_failure(app, scripts_loaded, enter_error.to_string(), finish_error),
        }
    }

    fn retry_pending_cleanup(&mut self) -> Result<(), PlayError> {
        let Some(mut pending) = self.cleanup_pending.take() else {
            return Ok(());
        };
        match pending.app.finish() {
            Ok(()) => Ok(()),
            Err(OwnedAppFinishError::ManagedCleanup(error)) => {
                let failure = PlayError::backend(format!(
                    "{}; managed play cleanup is still pending: {error}",
                    pending.error
                ));
                self.cleanup_pending = Some(pending);
                Err(failure)
            }
            Err(OwnedAppFinishError::Shutdown(error)) => Err(PlayError::backend(format!(
                "{}; managed play cleanup completed, but application shutdown failed: {error}",
                pending.error
            ))),
        }
    }

    #[cfg(feature = "project-tests")]
    fn viewport_size(&self) -> (u32, u32) {
        (self.viewport.width.max(1), self.viewport.height.max(1))
    }

    /// Build the simulation `App`: a windowless world with the node runtime and
    /// no engine package. No `FixedTimestep` resource is installed, so
    /// `FixedUpdate` runs once per frame for deterministic stepping.
    #[cfg(any(test, feature = "test-support"))]
    pub fn build_app() -> App {
        app_stack::build_node_app()
    }

    /// Build the scripting-enabled `App`: the node runtime plus the managed
    /// scripting runtime (`MinimalPlugins` supplies `Time` so scripts see a
    /// frame delta), native script API plugins, and the console plugin so C#
    /// `Debug.Log` output can be drained.
    #[cfg(any(test, feature = "test-support"))]
    pub fn build_scripting_app() -> App {
        app_stack::build_scripting_app()
    }

    /// Install the engine packages the project at `project_root` enables, as
    /// entering Play in a host that links `linked_packages` does.
    #[cfg(any(test, feature = "test-support"))]
    pub fn apply_project_engine_packages(
        app: &mut App,
        project_root: &Path,
        linked_packages: &'static [&'static str],
    ) -> Result<(), PlayError> {
        project_config::apply_engine_packages(
            app,
            project_root,
            Self::new(linked_packages).game_screen(),
            presenter::PlayAdapter::Project,
            RuntimeRole::Client,
            linked_packages,
        )
    }

    /// Load the source project's native C-ABI plugins into `app` and wire any
    /// Rust scripts they carry, returning the loaded package names for the play
    /// log. Prebuilt dev dylibs only (no build-on-play); a missing artifact is a
    /// fatal, actionable [`PlayError`] surfaced through the normal enter-failure
    /// path, as is a shipped library missing for this target or not matching it.
    /// See `project_config::resolve_native_plugins`.
    ///
    /// A project that declares no plugin and does not select `acacia-script-rs`
    /// plays with no Rust script wired, as its built player does: the player's
    /// `scripting-rs` feature follows that package.
    ///
    /// Without the `native-play` feature this build carries no plugin loader at
    /// all, and a project that declares native plugins is refused rather than
    /// played without them: a silently script-less session looks like a project
    /// whose scripts do nothing.
    fn load_native_play_plugins(
        app: &mut App,
        project_root: &Path,
        role: RuntimeRole,
    ) -> Result<Vec<String>, PlayError> {
        let plugins = project_config::resolve_native_plugins(project_root, role)?;
        let prebuilt = project_config::resolve_prebuilt_plugins(project_root)?;
        #[cfg(not(feature = "native-play"))]
        if plugins.is_empty() && prebuilt.is_empty() {
            return Ok(Vec::new());
        }
        #[cfg(not(feature = "native-play"))]
        let _ = app;
        #[cfg(not(feature = "native-play"))]
        return Err(PlayError::backend(format!(
            "this editor was built without native-play, so it cannot load the project's native \
             plugins ({}) into its own process; play the project through the play child, which \
             links them itself",
            plugins
                .iter()
                .map(|plugin| plugin.declared.package_name.as_str())
                .chain(prebuilt.iter().map(|plugin| plugin.key.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        )));
        #[cfg(feature = "native-play")]
        {
            if plugins.is_empty() && prebuilt.is_empty() && !Self::project_selects_rust_scripts(project_root) {
                return Ok(Vec::new());
            }
            // Emit the native behaviour manifest beside the role's C# manifests (its
            // editor script-output dir). A project load lists the client's Rust scripts
            // from there in the Inspector attach list. Same dir the C#
            // `behavior_manifest.json` lives.
            let scripts_dir = project_config::scripts_dir(project_root, role);
            native_play::load_and_wire(app, &plugins, &prebuilt)?;
            native_play::write_manifest(app, &scripts_dir).map_err(PlayError::backend)?;
            Ok(plugins
                .into_iter()
                .map(|plugin| plugin.declared.package_name.clone())
                .chain(prebuilt.into_iter().map(|plugin| plugin.key))
                .collect())
        }
    }

    /// Whether the executable links Rust scripts or the project declares native
    /// plugins. `enter` uses this to keep authored per-node script
    /// tables - and not reject an authored-scripts world as "unbuilt" - when the
    /// project's scripts are native Rust rather than C#: those tables become the
    /// runtime's language-agnostic pending-script fields the native attach drains.
    /// A resolution failure conservatively reports `false`; the real, actionable
    /// error then surfaces from `load_native_play_plugins` during the load itself.
    fn project_has_native_scripts(project_root: &Path, role: RuntimeRole) -> bool {
        #[cfg(feature = "native-play")]
        if acacia_script_host::registry::NativeScriptRegistry::has_linked_records()
            && Self::project_selects_rust_scripts(project_root)
        {
            return true;
        }
        project_config::resolve_native_plugins(project_root, role)
            .map(|plugins| !plugins.is_empty())
            .unwrap_or(false)
    }

    /// Whether the project selects the `acacia-script-rs` engine package, the
    /// one its built player wires linked Rust scripts for. A manifest that does
    /// not load or resolve reports `false`.
    #[cfg(feature = "native-play")]
    fn project_selects_rust_scripts(project_root: &Path) -> bool {
        acacia_project::manifest::ProjectManifest::load(project_root)
            .ok()
            .and_then(|manifest| manifest.resolve_engine_packages().ok())
            .is_some_and(|packages| packages.contains("acacia-script-rs"))
    }

    /// Load the project's built C# scripts into `app`, wiring console log
    /// capture. Returns `Ok(Some(state))` when managed scripts loaded,
    /// `Ok(None)` when there was no managed assembly, or `Err` on failure.
    fn load_scripting(
        app: &mut App,
        scripts_dir: &Path,
        settings: &[acacia_app::settings::SettingsFile],
    ) -> Result<Option<ScriptingState>, String> {
        app_stack::load_scripting(app, scripts_dir, settings)
    }
}

#[cfg(test)]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(tests::register);
}

#[cfg(test)]
mod tests;

#[cfg(feature = "project-tests")]
impl Drop for RuntimePlayBackend {
    fn drop(&mut self) {
        if self.test_session.is_some()
            && let Err(error) = acacia_test::ProjectTestWorker::shutdown_test_worker(self)
        {
            tracing::error!(%error, "project test cleanup failed while dropping the worker");
        }
    }
}
