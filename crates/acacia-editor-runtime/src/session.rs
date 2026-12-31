use std::any::Any;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;

use acacia_app::{App, ShutdownError};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor_play::PlayWorldTracker;
use acacia_inspection::PlaySessionId;
use acacia_node::NodeWatch;
use acacia_scripting_ffi::ffi::application::EditorPlayNativePayloadGuard;
use uuid::Uuid;

/// One active play session: the live world plus the identity needed to read it
/// back into a node file, and the state each linked package keeps for it.
pub struct PlaySession {
    /// What an inspection request names to mean this session.
    pub(super) id: PlaySessionId,
    pub(super) app: OwnedApp,
    /// Whether the session plays a client without a view, which has no
    /// picture and is told nothing of a Game View.
    pub(super) headless: bool,
    /// The project the session entered, whose imports it serves.
    pub(super) project_root: PathBuf,
    pub(super) node_id: Uuid,
    pub(super) node_name: String,
    pub(super) entities: Vec<Entity>,
    /// What each package keeps for the session, one value a type.
    pub(super) domains: Vec<Box<dyn Any + Send>>,
    /// The domains this session is inspected for: the host's providers and
    /// those its own plugins registered in its world. Dropped with the
    /// session, so a later session never serves a domain only this one did.
    pub(super) inspection: acacia_inspection::InspectionRegistry,
    /// Frames advanced since `enter`, monotonic.
    pub(super) frame: u64,
    /// `Some` when C# scripts are running; tracks the next unread console id.
    pub(super) scripting: Option<ScriptingState>,
    /// Which nodes changed since the editor was last answered.
    pub(super) node_watch: NodeWatch,
    /// What the editor was last sent of the running world.
    pub(super) sent_world: PlayWorldTracker,
    pub(super) sent_input: acacia_editor_play::PlayInputTracker,
    /// Held only for its `Drop`: the staged native-payload directory stays
    /// published in process state for exactly as long as this session runs.
    /// It is declared after `app` so managed teardown still sees the paths.
    pub(super) _native_payload: EditorPlayNativePayloadGuard,
}

impl PlaySession {
    /// The session's live world.
    pub fn world(&self) -> &World {
        &self.app.world
    }

    /// The session's live world, to change.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.app.world
    }

    /// What a package keeps of type `T` for the session, if it keeps any yet.
    pub fn domain<T: Any>(&self) -> Option<&T> {
        self.domains.iter().find_map(|domain| domain.downcast_ref())
    }

    /// What a package keeps of type `T` for the session, starting from its
    /// default the first time it is asked for.
    pub fn domain_mut<T: Any + Default + Send>(&mut self) -> &mut T {
        self.world_and_domain().1
    }

    /// The session's live world with what a package keeps of type `T`, for a
    /// package that changes both at once.
    pub fn world_and_domain<T: Any + Default + Send>(&mut self) -> (&mut World, &mut T) {
        let index = match self.domains.iter().position(|domain| domain.is::<T>()) {
            Some(index) => index,
            None => {
                self.domains.push(Box::new(T::default()));
                self.domains.len() - 1
            }
        };
        let domain = self.domains[index]
            .downcast_mut()
            .unwrap_or_else(|| unreachable!("the domain at {index} holds the type it was found by"));
        (&mut self.app.world, domain)
    }

    /// The session's app, for a test that adds to what its game runs.
    #[cfg(any(test, feature = "test-support"))]
    pub fn app_mut(&mut self) -> &mut App {
        &mut self.app
    }

    /// Reload the session's scripts through `managed_reload` in place of the
    /// managed runtime, for a test whose scripts were never built. The second
    /// argument resets package session state once the reload commits.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_managed_reload_for_tests(&mut self, managed_reload: ManagedReload) {
        self.app.set_managed_reload_for_tests(managed_reload);
    }

    /// Treat the session as one whose managed scripts run, for a test that
    /// reloads them through [`Self::set_managed_reload_for_tests`].
    #[cfg(any(test, feature = "test-support"))]
    pub fn mark_scripts_running_for_tests(&mut self) {
        self.scripting = Some(ScriptingState::default());
    }
}

/// Per-session managed-scripting state.
#[derive(Default)]
pub(super) struct ScriptingState {
    pub(super) next_log_id: u64,
    pub(super) log_loss_reported: bool,
}

type ManagedCleanup = fn(&mut acacia_ecs::World) -> Result<(), String>;
/// Function pointer replacing `acacia_runtime::reload_managed_play_with` in tests.
pub type ManagedReload =
    fn(&mut App, &mut dyn FnMut(&mut World)) -> Result<acacia_runtime::ManagedPlayScriptReloadReport, String>;

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub(super) enum OwnedAppFinishError {
    #[error("managed play cleanup failed: {0}")]
    ManagedCleanup(String),
    #[error("application shutdown failed: {0}")]
    Shutdown(ShutdownError),
}

#[cfg(test)]
std::thread_local! {
    static TEST_APP_SHUTDOWNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn teardown_managed_play(world: &mut acacia_ecs::World) -> Result<(), String> {
    acacia_runtime::teardown_managed_play(world)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn reload_managed_play(
    app: &mut App,
    before_reattach: &mut dyn FnMut(&mut World),
) -> Result<acacia_runtime::ManagedPlayScriptReloadReport, String> {
    acacia_runtime::reload_managed_play_with(app, before_reattach).map_err(|error| error.to_string())
}

pub(super) struct OwnedApp {
    app: Option<App>,
    finish_result: Option<Result<(), OwnedAppFinishError>>,
    managed_setup_in_progress: bool,
    managed_runtime_owned: bool,
    managed_cleanup: ManagedCleanup,
    managed_reload: ManagedReload,
    #[cfg(test)]
    test_managed_cleanup_required: bool,
}

impl OwnedApp {
    pub(super) fn new(app: App) -> Self {
        #[cfg(test)]
        let app = {
            let mut app = app;
            app.add_shutdown_hook("editor-test-counter", |_| {
                TEST_APP_SHUTDOWNS.with(|shutdowns| shutdowns.set(shutdowns.get() + 1));
                Ok(())
            });
            app
        };
        Self {
            app: Some(app),
            finish_result: None,
            managed_setup_in_progress: false,
            managed_runtime_owned: false,
            managed_cleanup: teardown_managed_play,
            managed_reload: reload_managed_play,
            #[cfg(test)]
            test_managed_cleanup_required: false,
        }
    }

    pub(super) fn begin_managed_setup(&mut self) {
        self.managed_setup_in_progress = true;
    }

    pub(super) fn complete_managed_setup(&mut self, loaded: bool) {
        self.managed_setup_in_progress = false;
        self.managed_runtime_owned = loaded;
    }

    pub(super) fn fail_managed_setup(&mut self) {
        self.managed_setup_in_progress = false;
        self.managed_runtime_owned = self.has_managed_runtime();
    }

    pub(super) fn finish(&mut self) -> Result<(), OwnedAppFinishError> {
        if let Some(result) = &self.finish_result {
            return result.clone();
        }

        let runtime_cleanup_required = (self.managed_runtime_owned
            || (self.managed_setup_in_progress && self.has_managed_dispatcher()))
            && self.has_managed_runtime();
        #[cfg(test)]
        let cleanup_required = runtime_cleanup_required || self.test_managed_cleanup_required;
        #[cfg(not(test))]
        let cleanup_required = runtime_cleanup_required;
        if cleanup_required {
            let managed_cleanup = self.managed_cleanup;
            managed_cleanup(&mut self.app_mut().world).map_err(OwnedAppFinishError::ManagedCleanup)?;
        }
        self.managed_runtime_owned = false;
        #[cfg(test)]
        {
            self.test_managed_cleanup_required = false;
        }

        self.managed_setup_in_progress = false;
        let mut app = self.app.take().expect("owned editor App is available");
        let result = app.shutdown().map_err(OwnedAppFinishError::Shutdown);
        #[cfg(feature = "project-tests")]
        super::testing::capture_logs(&mut app.world);
        self.finish_result = Some(result.clone());
        result
    }

    /// Reload the managed scripts of the live session in place.
    pub(super) fn reload_managed(
        &mut self,
        before_reattach: &mut dyn FnMut(&mut World),
    ) -> Result<acacia_runtime::ManagedPlayScriptReloadReport, String> {
        let managed_reload = self.managed_reload;
        managed_reload(self.app_mut(), before_reattach)
    }

    #[cfg(test)]
    pub(super) fn managed_cleanup_pending(&self) -> bool {
        self.test_managed_cleanup_required
            || ((self.managed_runtime_owned || (self.managed_setup_in_progress && self.has_managed_dispatcher()))
                && self.has_managed_runtime())
    }

    fn has_managed_runtime(&self) -> bool {
        acacia_runtime::managed_play_is_loaded(&self.app().world)
    }

    fn has_managed_dispatcher(&self) -> bool {
        self.app()
            .world
            .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
            .is_some()
    }

    fn app(&self) -> &App {
        self.app.as_ref().expect("owned editor App is available")
    }

    fn app_mut(&mut self) -> &mut App {
        self.app.as_mut().expect("owned editor App is available")
    }

    #[cfg(test)]
    pub(super) fn set_managed_cleanup_for_tests(&mut self, managed_cleanup: ManagedCleanup) {
        self.managed_cleanup = managed_cleanup;
        self.managed_runtime_owned = true;
        self.test_managed_cleanup_required = true;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn set_managed_reload_for_tests(&mut self, managed_reload: ManagedReload) {
        self.managed_reload = managed_reload;
    }

    #[cfg(test)]
    pub(super) fn reset_shutdown_count_for_tests() {
        TEST_APP_SHUTDOWNS.with(|shutdowns| shutdowns.set(0));
    }

    #[cfg(test)]
    pub(super) fn shutdown_count_for_tests() -> usize {
        TEST_APP_SHUTDOWNS.with(std::cell::Cell::get)
    }
}

impl Deref for OwnedApp {
    type Target = App;

    fn deref(&self) -> &Self::Target {
        self.app()
    }
}

impl DerefMut for OwnedApp {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.app_mut()
    }
}

impl Drop for OwnedApp {
    fn drop(&mut self) {
        if self.app.is_none() {
            return;
        }

        match self.finish() {
            Ok(()) => {}
            Err(OwnedAppFinishError::Shutdown(error)) => {
                tracing::error!(error = %error, "editor App shutdown failed during drop");
            }
            Err(OwnedAppFinishError::ManagedCleanup(error)) => {
                tracing::error!(
                    error = %error,
                    "managed play cleanup failed during editor App drop; retaining the App allocation"
                );
                if let Some(app) = self.app.take() {
                    std::mem::forget(app);
                }
            }
        }
    }
}

pub(super) struct CleanupPendingSession {
    pub(super) app: OwnedApp,
    pub(super) error: String,
    pub(super) scripts_loaded: bool,
}

#[cfg(test)]
#[path = "tests/session/mod.rs"]
mod tests;
