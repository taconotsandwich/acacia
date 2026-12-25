//! The session thread ticks only while the session has work. A tick says
//! when the next one is due, a served message or a wake asks for one, and a
//! session with nothing under way comes to rest: only its timers bring the
//! next tick, and a tick before them finds nothing to do.

use super::*;
use crate::session_thread::state::SessionState;
use acacia_editor::state::SnapshotHandle;

/// A frame interval no test waits out.
const LONG: Duration = Duration::from_secs(3600);

fn pump(interval: Duration) -> (Pump, tempfile::TempDir) {
    let temp = tempfile::tempdir().unwrap();
    let session = isolated_session(temp.path().join("user"));
    let mut pump = Pump::new(Arc::new(SessionFeed::default()), session.snapshot_handle());
    pump.run_frames(interval, Waker::from(Arc::new(Wakes::default())));
    (pump, temp)
}

/// A tick that leaves the session with work due at `due`.
fn left(due: Option<Instant>) -> Option<Tick> {
    Some(Tick {
        due,
        ..tick(frame()).unwrap()
    })
}

/// Whether the pump waits about one [`LONG`] interval for its next tick.
fn waits_out_the_interval(pump: &Pump) -> bool {
    pump.until_tick()
        .is_some_and(|wait| wait > LONG - HANDOFF_TIMEOUT && wait <= LONG)
}

#[test]
fn the_first_tick_is_due_as_soon_as_frames_run() {
    let (pump, _temp) = pump(LONG);

    assert!(pump.tick_due());
}

#[test]
fn a_tick_that_leaves_nothing_due_has_the_thread_wait_for_a_message() {
    let (mut pump, _temp) = pump(TICK);

    pump.ticked(left(None), None);
    std::thread::sleep(TICK * 4);

    assert_eq!(pump.until_tick(), None, "no tick is due however long it waits");
    assert!(!pump.tick_due());
}

#[test]
fn a_tick_with_work_under_way_has_the_next_tick_due_one_interval_on() {
    let (mut pump, _temp) = pump(LONG);

    pump.ticked(left(Some(Instant::now())), None);

    assert!(waits_out_the_interval(&pump), "{:?}", pump.until_tick());
}

#[test]
fn a_tick_that_leaves_a_timer_running_has_the_next_tick_due_at_its_time() {
    let (mut pump, _temp) = pump(TICK);

    pump.ticked(left(Some(Instant::now() + LONG)), None);

    assert!(waits_out_the_interval(&pump), "{:?}", pump.until_tick());
}

#[test]
fn a_timer_sooner_than_one_interval_waits_out_the_interval() {
    let (mut pump, _temp) = pump(LONG);

    pump.ticked(left(Some(Instant::now() + TICK)), None);

    assert!(waits_out_the_interval(&pump), "{:?}", pump.until_tick());
}

#[test]
fn asking_for_a_tick_at_rest_brings_one_once_the_interval_has_passed() {
    let (mut pump, _temp) = pump(LONG);
    pump.ticked(left(None), None);

    pump.ask_tick();

    assert!(waits_out_the_interval(&pump), "{:?}", pump.until_tick());
}

#[test]
fn asking_for_a_tick_long_after_the_last_brings_one_at_once() {
    let (mut pump, _temp) = pump(TICK);
    pump.ticked(left(None), None);
    std::thread::sleep(TICK * 2);

    pump.ask_tick();

    assert!(pump.tick_due());
}

#[test]
fn a_tick_asked_for_after_a_long_rest_is_followed_by_the_next_a_whole_interval_on() {
    let interval = Duration::from_secs(1);
    let (mut pump, _temp) = pump(interval);
    pump.ticked(left(None), None);
    std::thread::sleep(interval + Duration::from_millis(50));

    pump.ask_tick();
    assert!(pump.tick_due(), "the interval since the last tick has long passed");
    pump.ticked(left(Some(Instant::now())), None);

    assert!(!pump.tick_due(), "the rest it came out of counts for nothing");
    assert!(pump.until_tick().is_some_and(|wait| wait <= interval));
}

#[test]
fn asking_for_a_tick_brings_forward_one_that_waits_for_a_timer() {
    let (mut pump, _temp) = pump(TICK);
    pump.ticked(left(Some(Instant::now() + LONG)), None);
    std::thread::sleep(TICK * 2);

    pump.ask_tick();

    assert!(pump.tick_due());
}

#[test]
fn asking_for_a_tick_does_not_put_off_one_due_sooner() {
    let (mut pump, _temp) = pump(LONG);
    let work_due = Tick {
        editor_code: crate::managed_editor::EditorCodeTick {
            ran: true,
            updates_subscribed: false,
            work_due: true,
        },
        ..tick(frame()).unwrap()
    };
    pump.ticked(Some(work_due), None);
    assert!(pump.tick_due(), "posted work still due ticks again at once");

    pump.ask_tick();

    assert!(pump.tick_due());
}

#[test]
fn asking_for_a_tick_before_frames_run_ticks_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let session = isolated_session(temp.path().join("user"));
    let mut pump = Pump::new(Arc::new(SessionFeed::default()), session.snapshot_handle());

    pump.ask_tick();

    assert_eq!(pump.until_tick(), None);
}

/// A live session of an editor with no project open, on this thread.
pub(super) fn live_state(temp: &tempfile::TempDir) -> SessionState {
    let (_, logs) = acacia_console::LogCollector::channel();
    let renderer = || TestWorldView::new(1, 1);
    SessionState::live(
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(isolated_session(temp.path().join("user")))),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(renderer()),
                asset_preview: Box::new(renderer()),
                game_view: Box::new(renderer()),
                thumbnails: Box::new(renderer()),
            }),
            logs,
        })
        .unwrap(),
    )
}

/// Where the session publishes. Handing the handle out publishes once, so
/// a test takes it before it counts publishes.
pub(super) fn published_by(state: &SessionState) -> SnapshotHandle {
    state.services().unwrap().session().borrow().snapshot_handle()
}

/// Tick `state` at the frame interval from `now` on, each tick handed the
/// snapshot last published, until a tick leaves nothing under way. Answers
/// that tick and its time.
pub(super) fn tick_to_rest(state: &mut SessionState, snapshots: &SnapshotHandle, mut now: Instant) -> (Tick, Instant) {
    for _ in 0..64 {
        let tick = state.tick_at(&snapshots.read().snapshot, now).unwrap();
        if tick.due.is_none_or(|due| due > now) {
            return (tick, now);
        }
        now += TICK;
    }
    panic!("the session did not come to rest in 64 ticks");
}

#[test]
fn a_session_left_alone_comes_to_rest_and_a_tick_before_its_timers_does_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = live_state(&temp);
    let snapshots = published_by(&state);

    let (rested, at) = tick_to_rest(&mut state, &snapshots, Instant::now());
    let timer = rested.due.expect("background work rereads its files on a timer");
    let version = snapshots.version();

    // Halfway to the timer nothing woke the thread and no message came.
    let halfway = at + timer.saturating_duration_since(at) / 2;
    let again = state.tick_at(&snapshots.read().snapshot, halfway).unwrap();

    assert_eq!(again.due, Some(timer), "the tick found work of its own");
    assert!(!again.frame.carries_images());
    assert!(!again.refreshed);
    assert!(!again.windows_updated);
    assert!(again.frame.presentation.is_empty());
    assert_eq!(snapshots.version(), version, "a tick at rest published");
}

#[test]
fn a_surface_that_renders_keeps_the_session_ticking_until_it_has_settled() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = live_state(&temp);
    let snapshots = published_by(&state);
    let (_, at) = tick_to_rest(&mut state, &snapshots, Instant::now());
    state.set_metrics(crate::render_coordinator::tick::EditorSurfaceMetrics {
        world: Some(crate::game_view_metrics::RenderBufferMetrics::new(64, 48, 1.0)),
        asset_preview: None,
        game_view: None,
    });

    let now = at + TICK;
    let drawn = state.tick_at(&snapshots.read().snapshot, now).unwrap();
    assert!(drawn.frame.carries_images(), "the measured viewport draws its world");
    assert_eq!(drawn.due, Some(now), "a surface that rendered may render again");

    let (rested, _) = tick_to_rest(&mut state, &snapshots, now + TICK);
    assert!(!rested.frame.carries_images(), "the session rested on a tick that drew");
}
