use std::ops::{Deref, DerefMut};

use acacia_app::{App, ShutdownFailure};
use acacia_core::Entity;
use uuid::Uuid;

#[cfg(feature = "editor-package-acacia-input")]
use super::input;

/// One active play session: the live world plus the identity needed to read it
/// back into a node file.
pub(super) struct PlaySession {
    pub(super) app: OwnedApp,
    pub(super) node_id: Uuid,
    pub(super) node_name: String,
    pub(super) entities: Vec<Entity>,
    #[cfg(feature = "editor-package-acacia-input")]
    pub(super) pending_input: input::PendingPlayInput,
    /// Frames advanced since `enter`, monotonic.
    pub(super) frame: u64,
    /// `Some` when C# scripts are running; tracks the last drained console id.
    pub(super) scripting: Option<ScriptingState>,
}

/// Per-session managed-scripting state.
pub(super) struct ScriptingState {
    /// Highest `LogStore` entry id already forwarded to the editor console, so
    /// each `step` only emits newly produced log lines.
    pub(super) last_log_id: u64,
}

type ManagedCleanup = fn(&mut acacia_ecs::World) -> Result<(), String>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum OwnedAppFinishError {
    ManagedCleanup(String),
    Shutdown(ShutdownFailure),
}

impl std::fmt::Display for OwnedAppFinishError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ManagedCleanup(error) => {
                write!(formatter, "managed play cleanup failed: {error}")
            }
            Self::Shutdown(error) => write!(formatter, "application shutdown failed: {error}"),
        }
    }
}

impl std::error::Error for OwnedAppFinishError {}

#[cfg(test)]
std::thread_local! {
    static TEST_APP_SHUTDOWNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn teardown_managed_play(world: &mut acacia_ecs::World) -> Result<(), String> {
    acacia_runtime::teardown_managed_play(world).map(|_| ())
}

pub(super) struct OwnedApp {
    app: Option<App>,
    finish_result: Option<Result<(), OwnedAppFinishError>>,
    managed_setup_in_progress: bool,
    managed_runtime_owned: bool,
    managed_cleanup: ManagedCleanup,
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
            managed_cleanup(&mut self.app_mut().world)
                .map_err(OwnedAppFinishError::ManagedCleanup)?;
        }
        self.managed_runtime_owned = false;
        #[cfg(test)]
        {
            self.test_managed_cleanup_required = false;
        }

        self.managed_setup_in_progress = false;
        let mut app = self.app.take().expect("owned editor App is available");
        let result = app.shutdown().map_err(OwnedAppFinishError::Shutdown);
        self.finish_result = Some(result.clone());
        result
    }

    #[cfg(test)]
    pub(super) fn managed_cleanup_pending(&self) -> bool {
        self.test_managed_cleanup_required
            || ((self.managed_runtime_owned
                || (self.managed_setup_in_progress && self.has_managed_dispatcher()))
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
mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    use acacia_ecs::Resource;

    use super::*;

    struct DropProbe(Arc<AtomicUsize>);

    impl Resource for DropProbe {}

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn cleanup_fails(_world: &mut acacia_ecs::World) -> Result<(), String> {
        Err("cleanup failed".to_string())
    }

    fn cleanup_succeeds(_world: &mut acacia_ecs::World) -> Result<(), String> {
        Ok(())
    }

    fn cleanup_must_not_run(_world: &mut acacia_ecs::World) -> Result<(), String> {
        panic!("completed managed generation cleanup ran twice")
    }

    fn app_with_shutdown_counter(counter: Arc<AtomicUsize>) -> App {
        let mut app = App::new();
        app.add_shutdown_hook("editor-session-test-counter", move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        app
    }

    #[test]
    fn finish_and_drop_shutdown_app_exactly_once() {
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let mut app = OwnedApp::new(app_with_shutdown_counter(shutdowns.clone()));

        app.finish().expect("first finish should succeed");
        app.finish().expect("repeated finish should be a no-op");
        drop(app);

        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn failed_managed_cleanup_defers_shutdown_until_successful_retry() {
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let mut app = OwnedApp::new(app_with_shutdown_counter(shutdowns.clone()));
        app.set_managed_cleanup_for_tests(cleanup_fails);

        assert_eq!(
            app.finish().unwrap_err(),
            OwnedAppFinishError::ManagedCleanup("cleanup failed".to_string())
        );
        assert!(app.managed_cleanup_pending());
        assert_eq!(shutdowns.load(Ordering::SeqCst), 0);

        app.set_managed_cleanup_for_tests(cleanup_succeeds);
        app.finish().expect("cleanup retry should succeed");
        app.finish().expect("finished app should remain idempotent");
        drop(app);

        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn completed_managed_generation_is_not_cleaned_twice() {
        let shutdowns = Arc::new(AtomicUsize::new(0));
        let mut app = OwnedApp::new(app_with_shutdown_counter(shutdowns.clone()));
        app.managed_runtime_owned = true;
        app.managed_cleanup = cleanup_must_not_run;

        app.finish()
            .expect("a completed managed generation only needs App shutdown");
        drop(app);

        assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn shutdown_failure_is_terminal_cached_and_drops_the_app() {
        let hook_calls = Arc::new(AtomicUsize::new(0));
        let resource_drops = Arc::new(AtomicUsize::new(0));
        let mut app = App::new();
        app.add_resource(DropProbe(resource_drops.clone()));
        let observed_hook_calls = hook_calls.clone();
        app.add_shutdown_hook("terminal-failure", move |_| {
            observed_hook_calls.fetch_add(1, Ordering::SeqCst);
            Err("shutdown rejected".to_string())
        });
        let mut app = OwnedApp::new(app);

        let first = app.finish().expect_err("shutdown must fail");

        assert!(matches!(
            &first,
            OwnedAppFinishError::Shutdown(error) if error.to_string().contains("shutdown rejected")
        ));
        assert_eq!(app.finish(), Err(first));
        assert!(app.app.is_none());
        assert_eq!(hook_calls.load(Ordering::SeqCst), 1);
        assert_eq!(resource_drops.load(Ordering::SeqCst), 1);

        drop(app);
        assert_eq!(hook_calls.load(Ordering::SeqCst), 1);
        assert_eq!(resource_drops.load(Ordering::SeqCst), 1);
    }
}
