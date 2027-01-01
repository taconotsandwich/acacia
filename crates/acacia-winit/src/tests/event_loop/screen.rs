use acacia_core::engine::window_id_from_raw;
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_core::{Rect, WindowId};
use acacia_window::{
    PRIMARY_WINDOW_ID, ScreenOrientation, ScreenOrientations, WindowDescriptor, WindowEventKind, WindowEvents,
    WindowSafeArea, WindowState, Windows,
};

use super::*;
use crate::event_loop::tests::warnings::capture_warnings;

const PORTRAIT: ScreenOrientations = ScreenOrientations::PORTRAIT;
const UPSIDE_DOWN: ScreenOrientations = ScreenOrientations::PORTRAIT_UPSIDE_DOWN;
const LEFT: ScreenOrientations = ScreenOrientations::LANDSCAPE_LEFT;
const RIGHT: ScreenOrientations = ScreenOrientations::LANDSCAPE_RIGHT;

/// What a test's platform reports and how it holds a screen, with the sets
/// it was asked to hold.
#[derive(Default)]
struct MockPlatform {
    report: Option<ScreenReport>,
    /// The orientations the platform can never be held to; `None` for a
    /// platform that cannot hold a screen.
    never: Option<ScreenOrientations>,
    held: Vec<ScreenOrientations>,
}

#[derive(Clone, Default)]
struct MockScreen(Arc<Mutex<MockPlatform>>);

impl MockScreen {
    fn holding() -> Self {
        let screen = Self::default();
        screen.0.lock().unwrap().never = Some(ScreenOrientations::NONE);
        screen
    }

    fn report(&self, report: ScreenReport) {
        self.0.lock().unwrap().report = Some(report);
    }

    fn held(&self) -> Vec<ScreenOrientations> {
        self.0.lock().unwrap().held.clone()
    }
}

impl ScreenBackend for MockScreen {
    fn report(&mut self, _window: Option<&Window>) -> Option<ScreenReport> {
        self.0.lock().unwrap().report.clone()
    }

    fn hold(&mut self, _window: Option<&Window>, allowed: ScreenOrientations) -> Option<ScreenOrientations> {
        let mut platform = self.0.lock().unwrap();
        let never = platform.never?;
        platform.held.push(allowed);
        ScreenOrientations::from_bits(allowed.bits() & !never.bits())
    }
}

struct NoKeepAwake;

impl super::super::screen_awake::ScreenAwakeBackend for NoKeepAwake {
    fn acquire(&mut self) -> Result<(), String> {
        Err("not under test".to_owned())
    }

    fn release(&mut self) {}
}

/// A host with a primary and a second window in its world and no native
/// window, on the platform `screen`.
fn host_on(screen: impl ScreenBackend + 'static) -> AcaciaApp {
    let mut host = host_on_this_platform();
    host.screen = ScreenTracker::with_backend(screen);
    host
}

fn host_on_this_platform() -> AcaciaApp {
    let mut app = App::new();
    let primary = WindowState::default();
    let mut windows = Windows::from_primary(primary.clone());
    windows.insert(WindowState::from_descriptor_for(SECOND, &WindowDescriptor::default()));
    app.world.insert_resource(primary);
    app.world.insert_resource(windows);
    AcaciaApp::new_for_test(app, NoKeepAwake)
}

const SECOND: WindowId = window_id_from_raw(1);

fn state(host: &AcaciaApp, id: WindowId) -> WindowState {
    host.app.world.resource::<Windows>().get(id).unwrap().clone()
}

/// The windows that reported `ScreenChanged` since the last call, in order.
fn screen_changes(host: &mut AcaciaApp) -> Vec<WindowId> {
    let Some(mut events) = host.app.world.get_resource_mut::<WindowEvents>() else {
        return Vec::new();
    };
    events
        .drain()
        .filter(|event| matches!(event.kind, WindowEventKind::ScreenChanged))
        .map(|event| event.id)
        .collect()
}

fn portrait_phone() -> ScreenReport {
    ScreenReport {
        safe_area: WindowSafeArea {
            top: 132.0,
            right: 0.0,
            bottom: 63.0,
            left: 0.0,
        },
        cutouts: vec![Rect::new(444.0, 0.0, 192.0, 132.0)],
        orientation: Some(ScreenOrientation::Portrait),
    }
}

fn landscape_phone() -> ScreenReport {
    ScreenReport {
        safe_area: WindowSafeArea {
            top: 0.0,
            right: 63.0,
            bottom: 0.0,
            left: 132.0,
        },
        cutouts: vec![Rect::new(0.0, 444.0, 132.0, 192.0)],
        orientation: Some(ScreenOrientation::LandscapeLeft),
    }
}

#[test]
fn a_turned_screen_gives_its_window_the_new_values_and_one_event() {
    let screen = MockScreen::holding();
    screen.report(portrait_phone());
    let mut host = host_on(screen.clone());

    host.apply_created_window_screen(PRIMARY_WINDOW_ID);
    let held = state(&host, PRIMARY_WINDOW_ID);
    assert_eq!(held.safe_area, portrait_phone().safe_area);
    assert_eq!(held.display_cutouts, portrait_phone().cutouts);
    assert_eq!(held.orientation(), ScreenOrientation::Portrait);
    assert_eq!(screen_changes(&mut host), [PRIMARY_WINDOW_ID]);

    host.refresh_window_screen(PRIMARY_WINDOW_ID);
    assert!(
        screen_changes(&mut host).is_empty(),
        "a screen that reports the same again is no change"
    );

    screen.report(landscape_phone());
    host.refresh_window_screen(PRIMARY_WINDOW_ID);
    let held = state(&host, PRIMARY_WINDOW_ID);
    assert_eq!(held.safe_area, landscape_phone().safe_area);
    assert_eq!(held.display_cutouts, landscape_phone().cutouts);
    assert_eq!(held.reported_orientation, Some(ScreenOrientation::LandscapeLeft));
    assert_eq!(
        screen_changes(&mut host),
        [PRIMARY_WINDOW_ID],
        "a turn changes three values and is one event"
    );
    let primary = host.app.world.resource::<WindowState>().clone();
    assert_eq!(primary.safe_area, landscape_phone().safe_area);
    assert_eq!(primary.orientation(), ScreenOrientation::LandscapeLeft);
    assert_eq!(state(&host, SECOND).safe_area, WindowSafeArea::NONE);
}

#[test]
fn each_reported_value_alone_is_a_change() {
    let screen = MockScreen::holding();
    screen.report(portrait_phone());
    let mut host = host_on(screen.clone());
    host.apply_created_window_screen(PRIMARY_WINDOW_ID);
    assert_eq!(screen_changes(&mut host), [PRIMARY_WINDOW_ID]);

    let mut report = portrait_phone();
    report.safe_area.bottom = 0.0;
    screen.report(report.clone());
    host.refresh_window_screen(PRIMARY_WINDOW_ID);
    assert_eq!(state(&host, PRIMARY_WINDOW_ID).safe_area.bottom, 0.0);
    assert_eq!(screen_changes(&mut host), [PRIMARY_WINDOW_ID]);

    report.cutouts.clear();
    screen.report(report.clone());
    host.refresh_window_screen(PRIMARY_WINDOW_ID);
    assert!(state(&host, PRIMARY_WINDOW_ID).display_cutouts.is_empty());
    assert_eq!(screen_changes(&mut host), [PRIMARY_WINDOW_ID]);

    report.orientation = Some(ScreenOrientation::PortraitUpsideDown);
    screen.report(report);
    host.refresh_window_screen(PRIMARY_WINDOW_ID);
    assert_eq!(
        state(&host, PRIMARY_WINDOW_ID).orientation(),
        ScreenOrientation::PortraitUpsideDown
    );
    assert_eq!(screen_changes(&mut host), [PRIMARY_WINDOW_ID]);
}

#[test]
fn a_platform_with_nothing_to_say_leaves_the_window_as_it_is() {
    let screen = MockScreen::holding();
    screen.report(portrait_phone());
    let mut host = host_on(screen.clone());
    host.apply_created_window_screen(PRIMARY_WINDOW_ID);
    assert_eq!(screen_changes(&mut host), [PRIMARY_WINDOW_ID]);

    screen.0.lock().unwrap().report = None;
    host.refresh_window_screen(PRIMARY_WINDOW_ID);
    assert_eq!(state(&host, PRIMARY_WINDOW_ID).safe_area, portrait_phone().safe_area);
    assert!(screen_changes(&mut host).is_empty());

    host.refresh_window_screen(window_id_from_raw(9));
    assert!(
        host.app
            .world
            .resource::<Windows>()
            .get(window_id_from_raw(9))
            .is_none()
    );
    assert!(screen_changes(&mut host).is_empty());
}

#[test]
fn allowed_orientations_wait_for_the_window_and_report_what_the_platform_holds() {
    let screen = MockScreen::default();
    screen.0.lock().unwrap().never = Some(UPSIDE_DOWN);
    let mut host = host_on(screen.clone());

    host.apply_allowed_orientations_command(PRIMARY_WINDOW_ID, PORTRAIT | UPSIDE_DOWN);
    assert!(screen.held().is_empty(), "nothing is held before the window exists");
    assert_eq!(
        state(&host, PRIMARY_WINDOW_ID).allowed_orientations,
        ScreenOrientations::ALL
    );
    assert!(screen_changes(&mut host).is_empty());

    host.apply_allowed_orientations_command(PRIMARY_WINDOW_ID, LEFT | UPSIDE_DOWN);
    host.apply_created_window_screen(PRIMARY_WINDOW_ID);
    assert_eq!(
        screen.held(),
        [LEFT | UPSIDE_DOWN],
        "the last set asked for is the one held"
    );
    assert_eq!(
        state(&host, PRIMARY_WINDOW_ID).allowed_orientations,
        LEFT,
        "the state takes the set the platform holds, not the one asked for"
    );
    assert_eq!(host.app.world.resource::<WindowState>().allowed_orientations, LEFT);
    assert_eq!(screen_changes(&mut host), [PRIMARY_WINDOW_ID]);

    host.apply_created_window_screen(PRIMARY_WINDOW_ID);
    assert_eq!(screen.held(), [LEFT | UPSIDE_DOWN, LEFT | UPSIDE_DOWN]);
    assert!(
        screen_changes(&mut host).is_empty(),
        "the same set held again is no change"
    );

    host.apply_created_window_screen(SECOND);
    assert_eq!(screen.held().len(), 2, "a window that asked for nothing holds nothing");
    assert_eq!(state(&host, SECOND).allowed_orientations, ScreenOrientations::ALL);

    host.apply_allowed_orientations_command(SECOND, RIGHT);
    host.remove_native_window(SECOND);
    host.apply_created_window_screen(SECOND);
    assert_eq!(screen.held().len(), 2, "a closed window's request is dropped");
}

#[test]
fn a_tracker_applies_a_request_at_once_when_the_window_exists() {
    let screen = MockScreen::holding();
    let mut tracker = ScreenTracker::with_backend(screen.clone());

    assert_eq!(tracker.request(SECOND, RIGHT, false, None), None);
    assert!(screen.held().is_empty());
    assert_eq!(tracker.request(SECOND, LEFT | RIGHT, true, None), Some(LEFT | RIGHT));
    assert_eq!(screen.held(), [LEFT | RIGHT]);
    assert_eq!(tracker.on_window_created(SECOND, None), Some(LEFT | RIGHT));
    assert_eq!(tracker.on_window_created(PRIMARY_WINDOW_ID, None), None);
    tracker.forget(SECOND);
    assert_eq!(tracker.on_window_created(SECOND, None), None);
}

#[test]
fn a_platform_that_cannot_hold_a_screen_allows_every_orientation_and_warns_once() {
    let screen = MockScreen::default();
    screen.report(portrait_phone());
    let mut host = host_on(screen.clone());
    host.apply_created_window_screen(PRIMARY_WINDOW_ID);
    assert_eq!(screen_changes(&mut host), [PRIMARY_WINDOW_ID]);

    host.apply_allowed_orientations_command(PRIMARY_WINDOW_ID, PORTRAIT);
    host.apply_allowed_orientations_command(SECOND, LEFT);
    let ((), first) = capture_warnings(|| host.apply_created_window_screen(PRIMARY_WINDOW_ID));
    assert_eq!(
        first
            .iter()
            .filter(|entry| entry.contains("allowed orientations"))
            .count(),
        1,
        "the first set that cannot be held warns: {first:?}"
    );
    let ((), second) = capture_warnings(|| host.apply_created_window_screen(SECOND));
    assert_eq!(
        second
            .iter()
            .filter(|entry| entry.contains("allowed orientations"))
            .count(),
        0,
        "no later one warns again: {second:?}"
    );
    assert_eq!(
        state(&host, PRIMARY_WINDOW_ID).allowed_orientations,
        ScreenOrientations::ALL
    );
    assert_eq!(state(&host, SECOND).allowed_orientations, ScreenOrientations::ALL);
    assert_eq!(
        screen_changes(&mut host),
        [SECOND],
        "only the second window's first report is a change"
    );
}

#[test]
fn a_desktop_reports_no_screen_and_takes_a_set_of_orientations_as_a_no_op() {
    let mut host = host_on_this_platform();

    host.apply_allowed_orientations_command(PRIMARY_WINDOW_ID, PORTRAIT);
    let ((), created) = capture_warnings(|| host.apply_created_window_screen(PRIMARY_WINDOW_ID));
    assert_eq!(
        created
            .iter()
            .filter(|entry| entry.contains("allowed orientations"))
            .count(),
        1
    );
    host.apply_allowed_orientations_command(SECOND, LEFT | RIGHT);
    let ((), again) = capture_warnings(|| {
        host.apply_created_window_screen(SECOND);
        host.refresh_window_screen(PRIMARY_WINDOW_ID);
    });
    assert_eq!(again, Vec::<String>::new());

    for id in [PRIMARY_WINDOW_ID, SECOND] {
        let held = state(&host, id);
        assert_eq!(held.safe_area, WindowSafeArea::NONE);
        assert!(held.display_cutouts.is_empty());
        assert_eq!(held.reported_orientation, None);
        assert_eq!(held.allowed_orientations, ScreenOrientations::ALL);
    }
    assert!(screen_changes(&mut host).is_empty());

    let mut tracker = ScreenTracker::default();
    assert_eq!(
        tracker.request(PRIMARY_WINDOW_ID, PORTRAIT, true, None),
        Some(ScreenOrientations::ALL)
    );
}

#[test]
fn android_insets_become_a_safe_area_in_pixels() {
    assert_eq!(
        android_safe_area([12, 96, 0, 48]),
        WindowSafeArea {
            top: 96.0,
            right: 0.0,
            bottom: 48.0,
            left: 12.0,
        }
    );
    assert_eq!(android_safe_area([-1, -2, -3, -4]), WindowSafeArea::NONE);
    assert_eq!(larger_edges([0, 80, 5, 48], [3, 96, 0, 0]), [3, 96, 5, 48]);
    assert_eq!(larger_edges([3, 96, 0, 0], [0, 80, 5, 48]), [3, 96, 5, 48]);
}

#[test]
fn an_android_cutout_rectangle_is_a_rect_unless_it_is_empty() {
    assert_eq!(
        android_cutout([444, 0, 636, 132]),
        Some(Rect::new(444.0, 0.0, 192.0, 132.0))
    );
    assert_eq!(android_cutout([0, 0, 0, 0]), None);
    assert_eq!(android_cutout([10, 0, 10, 50]), None);
    assert_eq!(android_cutout([0, 20, 50, 20]), None);
    assert_eq!(android_cutout([50, 0, 40, 10]), None);
    assert_eq!(android_cutout([0, 50, 10, 40]), None);
    assert_eq!(android_cutout([0, 0, 1, 1]), Some(Rect::new(0.0, 0.0, 1.0, 1.0)));
}

#[test]
fn an_android_rotation_is_an_orientation_from_the_devices_natural_one() {
    use ScreenOrientation::{LandscapeLeft, LandscapeRight, Portrait, PortraitUpsideDown};

    let phone = [
        (0, 1080, 2400, Portrait),
        (1, 2400, 1080, LandscapeLeft),
        (2, 1080, 2400, PortraitUpsideDown),
        (3, 2400, 1080, LandscapeRight),
    ];
    let tablet = [
        (0, 2560, 1600, LandscapeLeft),
        (1, 1600, 2560, PortraitUpsideDown),
        (2, 2560, 1600, LandscapeRight),
        (3, 1600, 2560, Portrait),
    ];
    for (rotation, width, height, expected) in phone.into_iter().chain(tablet) {
        assert_eq!(
            android_orientation(rotation, width, height),
            Some(expected),
            "rotation {rotation} at {width} by {height}"
        );
    }
    assert_eq!(
        android_orientation(0, 1000, 1000),
        Some(Portrait),
        "a square is portrait"
    );
    assert_eq!(android_orientation(1, 1000, 1000), Some(PortraitUpsideDown));
    assert_eq!(android_orientation(4, 1080, 2400), None);
    assert_eq!(android_orientation(-1, 1080, 2400), None);
}

#[test]
fn an_android_orientation_request_holds_the_set_or_the_nearest_android_has() {
    let all = ScreenOrientations::ALL;
    let no_upside_down = PORTRAIT | LEFT | RIGHT;
    let cases = [
        (PORTRAIT, 1, PORTRAIT),
        (UPSIDE_DOWN, 9, UPSIDE_DOWN),
        (PORTRAIT | UPSIDE_DOWN, 12, PORTRAIT | UPSIDE_DOWN),
        (LEFT, 0, LEFT),
        (RIGHT, 8, RIGHT),
        (LEFT | RIGHT, 11, LEFT | RIGHT),
        (PORTRAIT | LEFT, 2, no_upside_down),
        (PORTRAIT | RIGHT, 2, no_upside_down),
        (no_upside_down, 2, no_upside_down),
        (UPSIDE_DOWN | LEFT, 13, all),
        (UPSIDE_DOWN | RIGHT, 13, all),
        (UPSIDE_DOWN | LEFT | RIGHT, 13, all),
        (PORTRAIT | UPSIDE_DOWN | LEFT, 13, all),
        (PORTRAIT | UPSIDE_DOWN | RIGHT, 13, all),
        (all, 13, all),
    ];
    for (allowed, value, applied) in cases {
        assert_eq!(
            android_requested_orientation(allowed),
            (value, applied),
            "asked for {allowed:?}"
        );
    }
}

#[test]
fn an_ios_interface_orientation_names_the_side_the_top_edge_points_to() {
    assert_eq!(ios_orientation(1), Some(ScreenOrientation::Portrait));
    assert_eq!(ios_orientation(2), Some(ScreenOrientation::PortraitUpsideDown));
    assert_eq!(ios_orientation(3), Some(ScreenOrientation::LandscapeLeft));
    assert_eq!(ios_orientation(4), Some(ScreenOrientation::LandscapeRight));
    assert_eq!(ios_orientation(0), None);
    assert_eq!(ios_orientation(5), None);
    assert_eq!(ios_orientation(-1), None);
}

#[test]
fn an_ios_lock_is_the_smallest_that_has_what_was_asked_for() {
    use IosOrientationLock::{Landscape, LandscapeAndPortrait, Portrait};

    let landscapes = LEFT | RIGHT;
    let cases = [
        (PORTRAIT, Portrait),
        (UPSIDE_DOWN, Portrait),
        (PORTRAIT | UPSIDE_DOWN, Portrait),
        (LEFT, Landscape),
        (RIGHT, Landscape),
        (landscapes, Landscape),
        (PORTRAIT | LEFT, LandscapeAndPortrait),
        (UPSIDE_DOWN | RIGHT, LandscapeAndPortrait),
        (ScreenOrientations::ALL, LandscapeAndPortrait),
    ];
    for (allowed, lock) in cases {
        let phone = match lock {
            Portrait => PORTRAIT,
            Landscape => landscapes,
            LandscapeAndPortrait => PORTRAIT | landscapes,
        };
        let pad = match lock {
            Portrait => PORTRAIT | UPSIDE_DOWN,
            Landscape => landscapes,
            LandscapeAndPortrait => ScreenOrientations::ALL,
        };
        assert_eq!(
            ios_orientation_lock(allowed, false),
            (lock, phone),
            "a phone asked for {allowed:?}"
        );
        assert_eq!(
            ios_orientation_lock(allowed, true),
            (lock, pad),
            "a pad asked for {allowed:?}"
        );
    }
}

#[test]
fn ios_safe_area_points_become_pixels_at_the_views_scale() {
    assert_eq!(
        ios_safe_area(59.0, 0.0, 34.0, 0.0, 3.0),
        WindowSafeArea {
            top: 177.0,
            right: 0.0,
            bottom: 102.0,
            left: 0.0,
        }
    );
    assert_eq!(
        ios_safe_area(0.0, 59.0, 21.0, 44.5, 2.0),
        WindowSafeArea {
            top: 0.0,
            right: 89.0,
            bottom: 42.0,
            left: 118.0,
        }
    );
    assert_eq!(ios_safe_area(-1.0, -2.0, -3.0, -4.0, 2.0), WindowSafeArea::NONE);
}
