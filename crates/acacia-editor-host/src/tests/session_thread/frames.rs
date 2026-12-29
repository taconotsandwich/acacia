//! A frontend that draws only when something changes is woken when, and only
//! when, the session has something new for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};
use std::time::Instant;

use acacia_profiler::{ProfilerFrameSummary, ProfilerSnapshot, ProfilerTarget};

use super::*;
use crate::play_builds::PlayBuildPrompt;
use crate::render_coordinator::tick::ProfilerPanelUpdate;
use crate::session_thread::frame::{AssetPreviewPicture, Tick};
use crate::viewport_contract::ViewportViewMode;
use crate::{editor_services::EditorServiceInputs, test_support::world_view::TestWorldView};

mod editor_code;
pub(crate) mod files;
#[cfg(unix)]
mod play_failure;
mod rest;
mod snapshot_builds;
mod window_updates;

/// How often the session ticks in these tests: fast, so waiting out a few
/// dozen ticks stays short.
const TICK: Duration = Duration::from_millis(2);

/// How long without news counts as settled: many ticks' worth.
const QUIET: Duration = Duration::from_millis(200);

/// Longer than the background work's own rescans of the session, which run
/// every few hundred milliseconds whether or not anything changed.
const RESCANS: Duration = Duration::from_secs(1);

/// Counts the times the session woke the frontend.
#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Wakes {
    fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

/// Have the session tick for a frontend, and count the wakes it gets.
fn watched(handle: &SessionHandle) -> Arc<Wakes> {
    let wakes = Arc::new(Wakes::default());
    handle.run_frames(TICK, Waker::from(wakes.clone()));
    // Messages are served in order: once this answers, the thread ticks.
    handle.with_session(|_| ());
    wakes
}

pub(super) fn live_session(temp: &tempfile::TempDir) -> (SessionThread, acacia_console::LogCollectorSender) {
    let user_files = temp.path().join("user");
    live_session_of(move || isolated_session(user_files))
}

/// Make the session `build` returns live, with the services a frontend uses.
fn live_session_of(
    build: impl FnOnce() -> EditorSession + Send + 'static,
) -> (SessionThread, acacia_console::LogCollectorSender) {
    let (logs, receiver) = acacia_console::LogCollector::channel();
    let thread = SessionThread::spawn_services(move || {
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(build())),
            managed_editor: std::rc::Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(TestWorldView::new(1, 1)),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(TestWorldView::new(1, 1)),
                thumbnails: Box::new(TestWorldView::new(1, 1)),
            }),
            logs: receiver,
        })
        .map_err(Into::into)
    })
    .expect("spawn the live session thread");
    (thread, logs)
}

/// Wait until the revision has not moved for [`QUIET`], and say whether that
/// happened before [`HANDOFF_TIMEOUT`].
fn settles(handle: &SessionHandle) -> bool {
    let started = Instant::now();
    let mut revision = handle.revision();
    let mut since = Instant::now();
    while started.elapsed() < HANDOFF_TIMEOUT {
        std::thread::sleep(TICK);
        let now = handle.revision();
        if now != revision {
            revision = now;
            since = Instant::now();
        } else if since.elapsed() >= QUIET {
            return true;
        }
    }
    false
}

fn wait_for_revision_after(handle: &SessionHandle, revision: u64) -> bool {
    let started = Instant::now();
    while started.elapsed() < HANDOFF_TIMEOUT {
        if handle.revision() > revision {
            return true;
        }
        std::thread::sleep(TICK);
    }
    false
}

fn frame() -> SessionFrame {
    SessionFrame {
        viewport_view: (ViewportViewMode::D3, false),
        viewport_follows_game_camera_effects: false,
        declarations: Default::default(),
        world_frame: None,
        asset_preview: None,
        game_view_frame: None,
        game_view_camera_status: None,
        profiler: None,
        is_building: false,
        rebuild_prompt: None,
        window_close_prompts: Vec::new(),
        notifications: Vec::new(),
        close_requested: false,
        presentation: Vec::new(),
    }
}

/// An Asset Preview still, as a tick that decodes an image asset makes one.
fn asset_preview_still() -> AssetPreviewPicture {
    AssetPreviewPicture::Image(Arc::new(image::RgbaImage::new(1, 1)))
}

#[test]
fn a_window_close_prompt_wakes_the_frontend_and_survives_a_parked_frame() {
    let temp = tempfile::tempdir().unwrap();
    let session = isolated_session(temp.path().join("user"));
    let feed = Arc::new(SessionFeed::default());
    let mut pump = Pump::new(feed.clone(), session.snapshot_handle());
    let wakes = Arc::new(Wakes::default());
    pump.run_frames(TICK, Waker::from(wakes.clone()));
    pump.ticked(tick(frame()), None);
    let _ = feed.take();
    let before = wakes.count();
    let prompt = crate::managed_editor::WindowClosePrompt {
        id: "palette".into(),
        instance: 1,
        request: 1,
        title: "Palette".into(),
        message: "Save the palette edits?".into(),
    };
    pump.ticked(
        tick(SessionFrame {
            window_close_prompts: vec![prompt.clone()],
            ..frame()
        }),
        None,
    );
    assert_eq!(wakes.count(), before + 1, "a prompt alone wakes an idle frontend");
    pump.ticked(
        tick(SessionFrame {
            is_building: true,
            ..frame()
        }),
        None,
    );
    let taken = feed.take().unwrap();
    assert!(taken.is_building);
    assert_eq!(
        taken.window_close_prompts,
        vec![prompt],
        "a newer parked frame keeps an unanswered prompt"
    );
}

#[test]
fn a_request_to_close_wakes_the_frontend_and_survives_a_parked_frame() {
    let temp = tempfile::tempdir().unwrap();
    let session = isolated_session(temp.path().join("user"));
    let feed = Arc::new(SessionFeed::default());
    let mut pump = Pump::new(feed.clone(), session.snapshot_handle());
    let wakes = Arc::new(Wakes::default());
    pump.run_frames(TICK, Waker::from(wakes.clone()));
    pump.ticked(tick(frame()), None);
    assert!(!feed.take().unwrap().close_requested);
    let before = wakes.count();

    pump.ticked(
        tick(SessionFrame {
            close_requested: true,
            ..frame()
        }),
        None,
    );
    assert_eq!(wakes.count(), before + 1, "the request alone wakes an idle frontend");
    pump.ticked(
        tick(SessionFrame {
            is_building: true,
            ..frame()
        }),
        None,
    );

    let taken = feed.take().unwrap();
    assert!(taken.is_building);
    assert!(taken.close_requested, "a newer parked frame keeps the request");
}

#[test]
fn closing_an_editor_with_a_window_asks_its_frontend_once_and_stops_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();
    watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    handle.take_frame();

    let closed = handle.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_CLOSE));
    assert!(closed.is_success(), "{closed:?}");
    let asked = || handle.take_frame().is_some_and(|frame| frame.close_requested);
    let started = Instant::now();
    while !asked() {
        assert!(started.elapsed() < HANDOFF_TIMEOUT, "no frame carries the request");
        std::thread::sleep(TICK);
    }

    handle.with_session(|session| session.lock_script_reload());
    assert!(settles(&handle));
    assert!(!asked(), "a later frame does not ask again");
    let stopping = handle.with_services(|services| (services.stop_requested(), services.agentic_stopping()));
    assert_eq!(stopping, Some((false, false)), "the frontend decides whether to close");
    thread.stop().unwrap();
}

/// A live profiler update listing frames up to `newest`.
fn profiler_update(newest: u64) -> ProfilerPanelUpdate {
    ProfilerPanelUpdate {
        snapshot: ProfilerSnapshot {
            target: ProfilerTarget::EditorViewport,
            summaries: (0..=newest)
                .map(|frame_number| ProfilerFrameSummary {
                    frame_number,
                    total_us: 1_000.0,
                })
                .collect(),
            selected_frame: None,
        },
        target: ProfilerTarget::EditorViewport,
        config: acacia_profiler::ProfilerConfig {
            enabled: true,
            ..acacia_profiler::ProfilerConfig::default()
        },
        follow_live: true,
        enabled: true,
        counters: Vec::new(),
        gauges: Vec::new(),
        target_note: None,
    }
}

fn tick(frame: SessionFrame) -> Option<Tick> {
    Some(Tick {
        frame,
        refreshed: false,
        windows_updated: false,
        editor_code: Default::default(),
        due: None,
    })
}

#[test]
fn a_changed_snapshot_raises_the_revision_and_wakes_the_frontend_before_the_reply() {
    let temp = tempfile::tempdir().unwrap();
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    let wakes = watched(&handle);
    let revision = handle.revision();
    let woken = wakes.count();

    handle.with_session(|session| session.lock_script_reload());

    assert!(handle.revision() > revision);
    assert!(wakes.count() > woken);
    thread.stop().unwrap();
}

#[test]
fn a_publish_that_changes_nothing_wakes_nobody() {
    let temp = tempfile::tempdir().unwrap();
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    let wakes = watched(&handle);
    let revision = handle.revision();
    let version = handle.version();
    let woken = wakes.count();

    handle.with_session(|_| ());
    std::thread::sleep(QUIET);

    assert!(handle.version() > version, "the session did publish again");
    assert_eq!(handle.revision(), revision);
    assert_eq!(wakes.count(), woken);
    assert!(handle.take_frame().is_none());
    thread.stop().unwrap();
}

#[test]
fn an_idle_live_session_hands_over_its_state_once_then_wakes_nobody() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();
    let wakes = watched(&handle);

    assert!(
        wait_for_revision_after(&handle, 0),
        "the first tick reports the session's state"
    );
    assert!(settles(&handle), "an idle session keeps finding news");
    handle.take_frame();
    let revision = handle.revision();
    let woken = wakes.count();
    std::thread::sleep(QUIET);

    assert_eq!(handle.revision(), revision);
    assert_eq!(wakes.count(), woken, "an idle session wakes nobody");
    assert!(handle.take_frame().is_none());
    thread.stop().unwrap();
}

#[test]
fn an_idle_live_session_publishes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();
    watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    let version = handle.version();

    std::thread::sleep(RESCANS);

    assert_eq!(
        handle.version(),
        version,
        "a tick that changed nothing has nothing to publish"
    );
    thread.stop().unwrap();
}

#[test]
fn a_log_line_reaches_an_idle_frontend_at_once() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, logs) = live_session(&temp);
    let handle = thread.handle();
    let wakes = watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    let revision = handle.revision();
    let woken = wakes.count();

    logs.send(acacia_console::LogEntry {
        id: 1,
        timestamp_ms: 0.0,
        frame_number: None,
        level: acacia_console::LogLevel::Warning,
        category: "frames".into(),
        message: "arrived while idle".into(),
        source: acacia_console::LogSource::Engine,
        stack_trace: None,
        context_entity: None,
    });

    assert!(
        wait_for_revision_after(&handle, revision),
        "the next tick drains the log into the console and says so"
    );
    assert!(wakes.count() > woken);
    assert!(
        handle
            .read()
            .snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message == "arrived while idle")
    );
    thread.stop().unwrap();
}

#[test]
fn a_log_line_a_tick_drained_is_told_as_a_console_event() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, logs) = live_session(&temp);
    let handle = thread.handle();
    watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    let revision = handle.revision();

    logs.send(acacia_console::LogEntry {
        id: 1,
        timestamp_ms: 0.0,
        frame_number: None,
        level: acacia_console::LogLevel::Warning,
        category: "frames".into(),
        message: "told to the board".into(),
        source: acacia_console::LogSource::Engine,
        stack_trace: None,
        context_entity: None,
    });

    assert!(wait_for_revision_after(&handle, revision));
    // Messages are served in order: once this answers, the tick that drained
    // the line has delivered its events.
    handle.with_session(|_| ());
    let page = handle
        .board
        .as_ref()
        .expect("a live session has a board")
        .jobs
        .events()
        .observe(acacia_editor_protocol::agentic::ObserveArguments {
            topic: Some("console.changed".into()),
            limit: Some(16),
            ..Default::default()
        })
        .unwrap();
    let told = page["events"].as_array().unwrap().iter().any(|event| {
        event["data"]["entries"]
            .as_array()
            .is_some_and(|entries| entries.iter().any(|entry| entry["message"] == "told to the board"))
    });
    assert!(told, "the console event of the drained line is missing: {page}");
    thread.stop().unwrap();
}

#[test]
fn a_dock_change_on_the_session_thread_wakes_the_frontend_before_the_reply() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();
    let wakes = watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    let revision = handle.revision();
    let dock_revision = handle.dock_revision();
    let woken = wakes.count();

    handle.with_services(|services| {
        services
            .dock()
            .borrow_mut()
            .toggle_panel(acacia_editor::panels::PROFILER);
    });

    assert!(handle.revision() > revision);
    assert!(handle.dock_revision() > dock_revision);
    assert!(wakes.count() > woken);
    thread.stop().unwrap();
}

#[test]
fn a_frame_not_yet_taken_keeps_what_happened_once_and_the_newest_state() {
    let temp = tempfile::tempdir().unwrap();
    let session = isolated_session(temp.path().join("user"));
    let feed = Arc::new(SessionFeed::default());
    let mut pump = Pump::new(feed.clone(), session.snapshot_handle());
    let wakes = Arc::new(Wakes::default());
    pump.run_frames(TICK, Waker::from(wakes.clone()));

    pump.ticked(tick(frame()), None);
    assert_eq!(wakes.count(), 1, "the first tick reports the session's state");
    pump.ticked(tick(frame()), None);
    assert_eq!(wakes.count(), 1, "a tick that changed nothing wakes nobody");
    pump.ticked(
        tick(SessionFrame {
            rebuild_prompt: Some(PlayBuildPrompt {
                title: "Rebuild Scripts",
                reason: "A script changed.".into(),
            }),
            game_view_camera_status: Some("Camera2D".into()),
            ..frame()
        }),
        None,
    );
    pump.ticked(
        tick(SessionFrame {
            is_building: true,
            ..frame()
        }),
        None,
    );
    assert_eq!(wakes.count(), 3);

    let taken = feed.take().expect("a frame waits for the frontend");
    assert!(taken.is_building, "the newest state wins");
    assert_eq!(
        taken.rebuild_prompt.map(|prompt| prompt.reason),
        Some("A script changed.".to_owned()),
        "the prompt shown once is not lost to a later tick"
    );
    assert_eq!(
        taken.game_view_camera_status.as_deref(),
        Some("Camera2D"),
        "the camera status the Game View last reported is kept"
    );
    assert!(feed.take().is_none());
}

#[test]
fn a_tick_that_only_made_an_image_wakes_the_frontend_without_raising_the_revision() {
    let temp = tempfile::tempdir().unwrap();
    let session = isolated_session(temp.path().join("user"));
    let feed = Arc::new(SessionFeed::default());
    let mut pump = Pump::new(feed.clone(), session.snapshot_handle());
    let wakes = Arc::new(Wakes::default());
    pump.run_frames(TICK, Waker::from(wakes.clone()));
    pump.ticked(tick(frame()), None);
    feed.take();
    let revision = feed.revision();

    pump.ticked(
        tick(SessionFrame {
            asset_preview: Some(asset_preview_still()),
            ..frame()
        }),
        None,
    );

    assert_eq!(wakes.count(), 2, "the image is drawn at once");
    assert_eq!(
        feed.revision(),
        revision,
        "the panels around the image have nothing new to show"
    );
    assert!(feed.take().is_some_and(|frame| frame.asset_preview.is_some()));
}

#[test]
fn an_image_tick_does_not_resend_an_unchanged_profiler_update() {
    let temp = tempfile::tempdir().unwrap();
    let session = isolated_session(temp.path().join("user"));
    let feed = Arc::new(SessionFeed::default());
    let mut pump = Pump::new(feed.clone(), session.snapshot_handle());
    let wakes = Arc::new(Wakes::default());
    pump.run_frames(TICK, Waker::from(wakes.clone()));
    pump.ticked(
        tick(SessionFrame {
            profiler: Some(profiler_update(7)),
            ..frame()
        }),
        None,
    );
    assert!(feed.take().is_some_and(|frame| frame.profiler.is_some()));

    pump.ticked(
        tick(SessionFrame {
            asset_preview: Some(asset_preview_still()),
            profiler: Some(profiler_update(7)),
            ..frame()
        }),
        None,
    );

    let taken = feed.take().expect("the image waits for the frontend");
    assert!(taken.asset_preview.is_some());
    assert!(
        taken.profiler.is_none(),
        "the profiler panel already shows these frames"
    );
}

#[test]
fn a_tick_that_only_moved_the_profiler_wakes_without_raising_the_revision() {
    let temp = tempfile::tempdir().unwrap();
    let session = isolated_session(temp.path().join("user"));
    let feed = Arc::new(SessionFeed::default());
    let mut pump = Pump::new(feed.clone(), session.snapshot_handle());
    let wakes = Arc::new(Wakes::default());
    pump.run_frames(TICK, Waker::from(wakes.clone()));
    pump.ticked(
        tick(SessionFrame {
            profiler: Some(profiler_update(7)),
            ..frame()
        }),
        None,
    );
    feed.take();
    let revision = feed.revision();

    pump.ticked(
        tick(SessionFrame {
            profiler: Some(profiler_update(8)),
            ..frame()
        }),
        None,
    );

    assert_eq!(wakes.count(), 2, "the new profiler frame is drawn at once");
    assert_eq!(
        feed.revision(),
        revision,
        "nothing but the profiler panel has anything new to show"
    );
    let taken = feed.take().expect("the update waits for the frontend");
    assert_eq!(taken.profiler.map(|update| update.snapshot.summaries.len()), Some(9));
}

/// Mounting an extension panel opens its window on the session's next tick,
/// whether or not the frontend syncs the dock.
#[test]
fn a_tick_opens_the_windows_of_mounted_extension_panels() {
    use crate::managed_editor::{
        EditorWindowDeclaration, ExtensionProvider, LoadedEditorDeclarations, ManagedEditorDeclarations,
    };
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();
    handle.with_services(|services| {
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                ManagedEditorDeclarations {
                    windows: vec![EditorWindowDeclaration {
                        id: "rust.window".into(),
                        title: "Rust window".into(),
                        category: "Test".into(),
                        default_dock_area: "Right".into(),
                        instances: Default::default(),
                        opens: vec![],
                    }],
                    ..Default::default()
                },
                ExtensionProvider::Linked,
            ))
            .unwrap();
        services.dock().borrow_mut().open_or_select_panel("rust.window");
    });
    let _wakes = watched(&handle);

    // A Rust window has no handler to open it with, which the attempt reports.
    let started = Instant::now();
    let attempted = loop {
        let reported = handle
            .read()
            .snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("no executable Rust window handler"));
        if reported || started.elapsed() > HANDOFF_TIMEOUT {
            break reported;
        }
        std::thread::sleep(TICK);
    };
    assert!(attempted, "no tick tried to open the mounted window");
    thread.stop().unwrap();
}
