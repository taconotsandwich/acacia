use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use acacia_window::WindowId;

use super::*;

#[derive(Clone, Default)]
struct WarningCollector(Arc<Mutex<Vec<String>>>);

impl tracing::Subscriber for WarningCollector {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        *metadata.level() == tracing::Level::WARN
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        if *event.metadata().level() != tracing::Level::WARN {
            return;
        }
        struct Visitor(String);
        impl tracing::field::Visit for Visitor {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if !self.0.is_empty() {
                    self.0.push(' ');
                }
                self.0.push_str(&format!("{}={value:?}", field.name()));
            }
        }
        let mut visitor = Visitor(String::new());
        event.record(&mut visitor);
        self.0.lock().unwrap().push(visitor.0);
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

fn capture_warnings<T>(action: impl FnOnce() -> T) -> (T, Vec<String>) {
    let collector = WarningCollector::default();
    let result = acacia_tracing_test_support::with_subscriber(collector.clone(), action);
    let warnings = collector.0.lock().unwrap().clone();
    (result, warnings)
}

#[derive(Clone, Default)]
struct MockCounts {
    acquires: Arc<AtomicUsize>,
    releases: Arc<AtomicUsize>,
}

struct MockBackend {
    counts: MockCounts,
    fail: bool,
}

impl MockBackend {
    fn new(fail: bool) -> (Self, MockCounts) {
        let counts = MockCounts::default();
        (
            Self {
                counts: counts.clone(),
                fail,
            },
            counts,
        )
    }
}

impl ScreenAwakeBackend for MockBackend {
    fn acquire(&mut self) -> Result<(), String> {
        self.counts.acquires.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            Err("mock unsupported".to_owned())
        } else {
            Ok(())
        }
    }

    fn release(&mut self) {
        self.counts.releases.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn per_window_requests_hold_assertion_until_last_window_closes() {
    let (backend, counts) = MockBackend::new(false);
    let mut tracker = ScreenAwakeTracker::with_backend(backend);
    let primary = WindowId::PRIMARY;
    let secondary = WindowId(1);

    assert!(tracker.set(primary, true));
    assert!(tracker.is_active(primary));
    assert_eq!(counts.acquires.load(Ordering::SeqCst), 1);
    assert_eq!(counts.releases.load(Ordering::SeqCst), 0);

    // Repeating on the same window or adding a second window does not re-acquire.
    assert!(tracker.set(primary, true));
    assert!(tracker.set(secondary, true));
    assert_eq!(counts.acquires.load(Ordering::SeqCst), 1);

    // Closing the first window keeps the assertion alive for the second.
    tracker.release_window(primary);
    assert!(!tracker.is_active(primary));
    assert!(tracker.is_active(secondary));
    assert_eq!(counts.releases.load(Ordering::SeqCst), 0);

    // Closing the last window releases the platform assertion.
    tracker.release_window(secondary);
    assert!(!tracker.is_active(secondary));
    assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
}

#[test]
fn exiting_or_dropping_tracker_releases_active_assertion() {
    let (backend, counts) = MockBackend::new(false);
    let mut tracker = ScreenAwakeTracker::with_backend(backend);
    assert!(tracker.set(WindowId::PRIMARY, true));
    assert_eq!(counts.acquires.load(Ordering::SeqCst), 1);
    assert_eq!(counts.releases.load(Ordering::SeqCst), 0);

    tracker.release_all();
    assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    assert!(!tracker.is_active(WindowId::PRIMARY));

    // Re-acquiring and dropping the tracker also releases once.
    assert!(tracker.set(WindowId::PRIMARY, true));
    assert_eq!(counts.acquires.load(Ordering::SeqCst), 2);
    drop(tracker);
    assert_eq!(counts.releases.load(Ordering::SeqCst), 2);
}

#[test]
fn unsupported_platform_stays_false_and_warns_once() {
    let (backend, counts) = MockBackend::new(true);
    let mut tracker = ScreenAwakeTracker::with_backend(backend);

    let (first, logs_first) = capture_warnings(|| tracker.set(WindowId::PRIMARY, true));
    assert!(!first);
    assert!(!tracker.is_active(WindowId::PRIMARY));
    let warns_first = logs_first
        .iter()
        .filter(|entry| entry.contains("keep screen awake"))
        .count();
    assert_eq!(warns_first, 1, "first unsupported request must log one warning");

    let (second, logs_second) = capture_warnings(|| tracker.set(WindowId::PRIMARY, true));
    assert!(!second);
    let warns_second = logs_second
        .iter()
        .filter(|entry| entry.contains("keep screen awake"))
        .count();
    assert_eq!(warns_second, 0, "subsequent unsupported requests must not warn again");
    assert_eq!(counts.releases.load(Ordering::SeqCst), 0);
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
#[test]
fn default_linux_backend_stays_false_and_warns_once() {
    let mut tracker = ScreenAwakeTracker::default();
    let (first, logs) = capture_warnings(|| tracker.set(WindowId::PRIMARY, true));
    assert!(!first);
    assert_eq!(
        logs.iter().filter(|entry| entry.contains("keep screen awake")).count(),
        1
    );
    let (second, logs_again) = capture_warnings(|| tracker.set(WindowId(2), true));
    assert!(!second);
    assert_eq!(
        logs_again
            .iter()
            .filter(|entry| entry.contains("keep screen awake"))
            .count(),
        0
    );
}

/// The execution state of the calling thread, read by setting `state` in its
/// place: `SetThreadExecutionState` answers with the state it replaces.
#[cfg(target_os = "windows")]
fn replace_thread_execution_state(state: u32) -> u32 {
    // SAFETY: `SetThreadExecutionState` takes a bitmask of Win32 power flags
    // for the calling thread and has no other precondition.
    unsafe { windows_sys::Win32::System::Power::SetThreadExecutionState(state) }
}

#[cfg(target_os = "windows")]
#[test]
fn windows_backend_holds_the_wake_request_until_the_last_window_releases_it() {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED};

    // The backend asks for the display too, but a session without a display
    // does not answer with that flag, so the system flag it sets in the same
    // call is the one read back.
    const HELD: u32 = ES_CONTINUOUS | ES_SYSTEM_REQUIRED;
    let secondary = WindowId(1);
    let mut tracker = ScreenAwakeTracker::default();

    assert!(tracker.set(WindowId::PRIMARY, true));
    assert!(tracker.set(secondary, true));
    assert_eq!(replace_thread_execution_state(HELD), HELD);

    tracker.release_window(WindowId::PRIMARY);
    assert_eq!(replace_thread_execution_state(HELD), HELD);

    tracker.release_window(secondary);
    assert_eq!(replace_thread_execution_state(ES_CONTINUOUS), ES_CONTINUOUS);

    assert!(tracker.set(WindowId::PRIMARY, true));
    assert_eq!(replace_thread_execution_state(HELD), HELD);
    tracker.release_all();
    assert_eq!(replace_thread_execution_state(ES_CONTINUOUS), ES_CONTINUOUS);

    assert!(tracker.set(secondary, true));
    drop(tracker);
    assert_eq!(replace_thread_execution_state(ES_CONTINUOUS), ES_CONTINUOUS);
}

#[test]
fn keep_awake_requested_before_native_window_exists_is_applied_on_create() {
    use acacia_app::App;
    use acacia_window::{PRIMARY_WINDOW_ID, WindowDescriptor, WindowState, Windows};

    use super::super::AcaciaApp;

    let mut app = App::new();
    let primary_state = WindowState::default();
    let mut windows = Windows::from_primary(primary_state.clone());
    let secondary = WindowId(1);
    windows.insert(WindowState::from_descriptor_for(
        secondary,
        &WindowDescriptor::default(),
    ));
    app.world.insert_resource(primary_state);
    app.world.insert_resource(windows);

    let (backend, counts) = MockBackend::new(false);
    let mut host = AcaciaApp::new_for_test(app, backend);

    // Request before the native window exists (including after a failed create).
    let ((), warnings) = capture_warnings(|| {
        host.apply_keep_screen_awake_command(PRIMARY_WINDOW_ID, true);
        host.apply_keep_screen_awake_command(secondary, true);
    });
    assert!(warnings.is_empty(), "pre-window request must not warn: {warnings:?}");
    assert_eq!(counts.acquires.load(Ordering::SeqCst), 0);
    assert!(!host.app.world.resource::<WindowState>().keep_screen_awake);
    assert!(
        !host
            .app
            .world
            .resource::<Windows>()
            .get(secondary)
            .unwrap()
            .keep_screen_awake
    );

    // Clearing a pending request before creation means create does not acquire.
    host.apply_keep_screen_awake_command(secondary, false);

    // Once the primary native window is created, its standing request applies.
    assert!(host.apply_created_window_keep_screen_awake(PRIMARY_WINDOW_ID));
    assert_eq!(counts.acquires.load(Ordering::SeqCst), 1);
    assert!(host.app.world.resource::<WindowState>().keep_screen_awake);
    assert!(
        host.app
            .world
            .resource::<Windows>()
            .get(PRIMARY_WINDOW_ID)
            .unwrap()
            .keep_screen_awake
    );

    // Secondary cleared its request before creation, so creating it stays false.
    assert!(!host.apply_created_window_keep_screen_awake(secondary));
    assert_eq!(counts.acquires.load(Ordering::SeqCst), 1);
    assert!(
        !host
            .app
            .world
            .resource::<Windows>()
            .get(secondary)
            .unwrap()
            .keep_screen_awake
    );

    // Closing a window with a pending (pre-create) request drops it cleanly.
    let tertiary = WindowId(2);
    host.apply_keep_screen_awake_command(tertiary, true);
    host.remove_native_window(tertiary);
    assert!(!host.apply_created_window_keep_screen_awake(tertiary));
}

#[test]
fn window_close_path_releases_keep_screen_awake_only_when_last_window_closes() {
    use acacia_app::App;
    use acacia_window::{PRIMARY_WINDOW_ID, WindowDescriptor, WindowState, Windows};

    use super::super::AcaciaApp;

    let mut app = App::new();
    let primary_state = WindowState::default();
    let mut windows = Windows::from_primary(primary_state.clone());
    let secondary = WindowId(1);
    windows.insert(WindowState::from_descriptor_for(
        secondary,
        &WindowDescriptor::default(),
    ));
    app.world.insert_resource(primary_state);
    app.world.insert_resource(windows);

    let (backend, counts) = MockBackend::new(false);
    let mut host = AcaciaApp::new_for_test(app, backend);

    host.apply_keep_screen_awake_command(PRIMARY_WINDOW_ID, true);
    host.apply_keep_screen_awake_command(secondary, true);
    assert!(host.apply_created_window_keep_screen_awake(PRIMARY_WINDOW_ID));
    assert!(host.apply_created_window_keep_screen_awake(secondary));
    assert_eq!(counts.acquires.load(Ordering::SeqCst), 1);
    assert_eq!(counts.releases.load(Ordering::SeqCst), 0);

    // Closing the secondary window through `remove_native_window` keeps the
    // platform wake assertion held for the still-open primary window.
    host.remove_native_window(secondary);
    assert!(host.app.world.resource::<Windows>().get(secondary).is_none());
    assert_eq!(counts.releases.load(Ordering::SeqCst), 0);

    // Closing the primary window through `remove_native_window` releases it.
    host.remove_native_window(PRIMARY_WINDOW_ID);
    assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
}

#[test]
fn quit_path_releases_keep_screen_awake_and_shuts_down_app() {
    use acacia_app::App;
    use acacia_window::{PRIMARY_WINDOW_ID, WindowState, Windows};

    use super::super::AcaciaApp;

    let shutdown_ran = Arc::new(AtomicUsize::new(0));
    let shutdown_flag = shutdown_ran.clone();
    let mut app = App::new();
    app.add_shutdown_hook("test-quit", move |_| {
        shutdown_flag.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    let primary_state = WindowState::default();
    app.world.insert_resource(Windows::from_primary(primary_state.clone()));
    app.world.insert_resource(primary_state);

    let (backend, counts) = MockBackend::new(false);
    let mut host = AcaciaApp::new_for_test(app, backend);

    host.apply_keep_screen_awake_command(PRIMARY_WINDOW_ID, true);
    assert!(host.apply_created_window_keep_screen_awake(PRIMARY_WINDOW_ID));
    assert_eq!(counts.acquires.load(Ordering::SeqCst), 1);
    assert_eq!(counts.releases.load(Ordering::SeqCst), 0);

    // Exercise the exact `ApplicationHandler::exiting` teardown path.
    host.finish_exiting();
    assert_eq!(counts.releases.load(Ordering::SeqCst), 1);
    assert_eq!(shutdown_ran.load(Ordering::SeqCst), 1);
}

#[test]
fn unsupported_window_icon_warns_once() {
    use acacia_app::App;
    use acacia_window::PRIMARY_WINDOW_ID;

    use super::super::AcaciaApp;

    let (backend, _) = MockBackend::new(false);
    let mut host = AcaciaApp::new_for_test(App::new(), backend);

    let (supported, logs_ok) = capture_warnings(|| host.apply_window_icon_support(PRIMARY_WINDOW_ID, None));
    assert!(supported);
    assert!(logs_ok.is_empty());

    let (first, logs_first) = capture_warnings(|| {
        host.apply_window_icon_support(
            PRIMARY_WINDOW_ID,
            Some("Wayland does not support per-window runtime icons"),
        )
    });
    assert!(!first);
    assert_eq!(
        logs_first
            .iter()
            .filter(|entry| entry.contains("runtime window icon"))
            .count(),
        1,
        "first unsupported set_icon must warn once, got: {logs_first:?}"
    );

    let (second, logs_second) = capture_warnings(|| {
        host.apply_window_icon_support(WindowId(1), Some("Wayland does not support per-window runtime icons"))
    });
    assert!(!second);
    assert_eq!(
        logs_second
            .iter()
            .filter(|entry| entry.contains("runtime window icon"))
            .count(),
        0,
        "subsequent unsupported set_icon calls must not warn again, got: {logs_second:?}"
    );
}
