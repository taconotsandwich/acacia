//! When background work next needs a tick that nothing wakes the session
//! for, and what wakes the session for the rest.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Wake, Waker};

use super::build_imports::Fixture;
use super::*;
use acacia_editor::host::NavBakeRequest;

/// Counts the times it was woken.
#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Wakes {
    fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

/// Background work of a session with no project open, and the sender of
/// its log channel.
struct Idle {
    session: EditorSession,
    background: BackgroundWorkCoordinator,
    render: RenderCoordinator,
    thumbnails: ThumbnailCache<image::RgbaImage>,
    logs: acacia_console::LogCollectorSender,
    _temp: tempfile::TempDir,
}

impl Idle {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let session = isolated_session(&temp);
        let (logs, receiver) = LogCollector::channel();
        let background = BackgroundWorkCoordinator::new(
            receiver,
            Some(Box::new(TestWorldView::new(1, 1))),
            &session,
            Rc::new(ProjectWindowCoordinator::from_installed_cli()),
        );
        let render = RenderCoordinator::new(
            Some(VisibleRenderers {
                viewport: Box::new(TestWorldView::new(1, 1)),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(TestWorldView::new(1, 1)),
            }),
            0,
        );
        Self {
            session,
            background,
            render,
            thumbnails: ThumbnailCache::new(|image| image),
            logs,
            _temp: temp,
        }
    }

    fn tick(&mut self, now: Instant) -> BackgroundWorkUpdate {
        self.background
            .tick(&mut self.session, &self.render, &self.thumbnails, now)
    }

    fn log(&self, message: &str) {
        self.logs.send(LogEntry {
            id: 0,
            timestamp_ms: 0.0,
            frame_number: 0,
            level: LogLevel::Log,
            category: "due-test".into(),
            message: message.to_owned().into(),
            source: LogSource::Engine,
            stack_trace: None,
            context_entity: None,
        });
    }
}

#[test]
fn the_sooner_of_two_times_is_the_earlier_one_and_never_is_no_time() {
    let now = Instant::now();
    let later = now + Duration::from_secs(1);

    assert_eq!(sooner(Some(now), Some(later)), Some(now));
    assert_eq!(sooner(Some(later), Some(now)), Some(now));
    assert_eq!(sooner(Some(later), None), Some(later));
    assert_eq!(sooner(None, Some(later)), Some(later));
    assert_eq!(sooner(None, None), None);
}

#[test]
fn idle_background_work_is_next_due_when_it_rereads_a_file() {
    let mut idle = Idle::new();
    let start = Instant::now();

    idle.tick(start);
    let due = idle
        .background
        .due(start)
        .expect("live background work keeps its timers");

    assert!(due > start, "nothing is under way");
    assert!(due <= start + FILE_REREAD_INTERVAL);
}

#[test]
fn background_work_that_shut_down_is_never_due() {
    let mut idle = Idle::new();
    idle.tick(Instant::now());

    idle.background.shutdown();

    assert_eq!(idle.background.due(Instant::now()), None);
    idle.background.set_waker(Waker::from(Arc::new(Wakes::default())));
}

#[test]
fn a_navmesh_bake_keeps_background_work_due_until_it_has_ended() {
    let mut idle = Idle::new();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    idle.background.set_nav_mesh_baker(Arc::new(
        move |_: NavBakeRequest| -> Result<acacia_editor::play::NavBakeReport, String> {
            let _ = held.lock().unwrap().recv();
            Err("the test let the bake go".into())
        },
    ));
    let start = Instant::now();
    idle.tick(start);

    idle.background
        .request_nav_mesh_bake(
            &mut idle.session,
            NavBakeRequest {
                vertices: Vec::new(),
                indices: Vec::new(),
                params: Default::default(),
            },
        )
        .unwrap();
    assert_eq!(
        idle.background.due(start),
        Some(start),
        "a bake waits for a tick to start it"
    );
    idle.tick(start);
    assert_eq!(idle.background.due(start), Some(start), "a bake is under way");

    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !idle.tick(start).refresh_hints.contains(&EditorRefreshHint::Jobs) {
        assert!(Instant::now() < deadline, "the bake did not end");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(idle.background.due(start).is_some_and(|due| due > start));
}

#[test]
fn an_import_under_way_keeps_background_work_due_until_it_has_ended() {
    let fixture = Fixture::new();
    let at_rest = || {
        let now = Instant::now();
        fixture.background.due(now).is_some_and(|due| due > now)
    };
    fixture.tick();
    fixture.until(at_rest);

    let release = fixture.hold_import();
    let now = Instant::now();
    assert_eq!(fixture.background.due(now), Some(now), "an import is under way");
    fixture.tick();
    let now = Instant::now();
    assert_eq!(fixture.background.due(now), Some(now), "a tick that found it running");

    release.send(()).unwrap();
    fixture.until(at_rest);
}

#[test]
fn a_log_entry_wakes_the_session_once_until_a_tick_drained_it() {
    let mut idle = Idle::new();
    let wakes = Arc::new(Wakes::default());
    idle.background.set_waker(Waker::from(wakes.clone()));

    idle.log("first");
    idle.log("second");
    assert_eq!(wakes.count(), 1, "one wake tells of all that waits");

    idle.tick(Instant::now());
    idle.log("third");
    assert_eq!(wakes.count(), 2, "an entry after the drain wakes again");
}

#[test]
fn a_settled_change_under_the_assets_wakes_the_session() {
    let fixture = Fixture::new();
    let (woken, wakes) = mpsc::channel();
    struct Told(Mutex<mpsc::Sender<()>>);
    impl Wake for Told {
        fn wake(self: Arc<Self>) {
            let _ = self.0.lock().unwrap().send(());
        }
    }
    fixture
        .background
        .set_waker(Waker::from(Arc::new(Told(Mutex::new(woken)))));

    std::fs::write(fixture.temp.path().join("assets/arrived.txt"), b"new").unwrap();

    wakes
        .recv_timeout(Duration::from_secs(30))
        .expect("no wake for the settled change");
}
