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
