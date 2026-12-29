use super::*;
use crate::editor_events::EditorEvent;
use crate::render_coordinator::VisibleRenderers;
use crate::test_support::arena_project::ArenaProject;
use crate::test_support::editor_events::Recorder;
use crate::test_support::world_view::TestWorldView;
use acacia_editor::panels::{ASSET_PREVIEW, GAME_VIEW, VIEWPORT};
use acacia_editor::play::PlaySessionState;
use acacia_editor::test_play_backend::{Backend, session};

fn controller(backend: Backend) -> PlayPresentation {
    controller_with(backend, &Rc::default())
}

fn controller_with(backend: Backend, events: &Rc<EditorEvents>) -> PlayPresentation {
    controller_of(session(backend), events)
}

fn controller_of(session: EditorSession, events: &Rc<EditorEvents>) -> PlayPresentation {
    crate::initialize_editor_registry();
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    let dock = Rc::new(RefCell::new(DockState::new()));
    dock.borrow_mut().select_panel(VIEWPORT);
    PlayPresentation::new(&Rc::new(RefCell::new(session)), &render, &dock, events)
}

/// Code that hears the play-mode hooks and events of a fresh controller.
fn heard_by(backend: Backend) -> (PlayPresentation, Rc<EditorEvents>, Rc<Recorder>) {
    let events = Rc::<EditorEvents>::default();
    let play = controller_with(backend, &events);
    let code = Recorder::new(&play.session);
    events.connect(code.clone(), &play.session.borrow());
    (play, events, code)
}

#[test]
fn play_mode_hooks_run_at_the_transitions_and_play_mode_changed_follows() {
    let (play, events, code) = heard_by(Backend::default());

    play.apply(None, PlayAction::Enter).unwrap();
    assert_eq!(code.take(), ["hook exitingEditMode in Edit"]);
    events.deliver(&play.session);
    let entered = code.take();
    assert_eq!(entered.len(), 2, "{entered:?}");
    assert_eq!(entered[0], EditorEvent::PlayModeChanged("Playing").to_json());
    let enter_log: serde_json::Value = serde_json::from_str(&entered[1]).unwrap();
    assert_eq!(enter_log["kind"], "consoleEntryReceived");
    assert_eq!(enter_log["entry"]["category"], "play");
    assert_eq!(enter_log["entry"]["level"], "Warning");

    play.apply(None, PlayAction::Pause).unwrap();
    events.deliver(&play.session);
    assert_eq!(code.take(), [EditorEvent::PlayModeChanged("Paused").to_json()]);

    play.apply(None, PlayAction::Stop).unwrap();
    assert_eq!(
        code.take(),
        ["hook exitingPlayMode in Paused", "hook enteringEditMode in Edit"]
    );
    events.deliver(&play.session);
    assert_eq!(code.take(), [EditorEvent::PlayModeChanged("Edit").to_json()]);

    play.apply(None, PlayAction::Stop).unwrap();
    assert!(code.take().is_empty(), "a stop in edit mode runs no hooks");
    play.render.shutdown();
}

#[test]
fn a_failed_enter_gives_the_code_back_to_edit_mode() {
    let (play, events, code) = heard_by(Backend {
        fail_enter: true,
        ..Backend::default()
    });

    assert!(play.apply(None, PlayAction::Enter).is_err());
    assert_eq!(
        code.take(),
        ["hook exitingEditMode in Edit", "hook enteringEditMode in Edit"]
    );
    events.deliver(&play.session);
    // Play never started, so the play mode never changed; only the play backend
    // presentation warning reached the console.
    let heard = code.take();
    assert_eq!(heard.len(), 1, "{heard:?}");
    let warning: serde_json::Value = serde_json::from_str(&heard[0]).unwrap();
    assert_eq!(warning["kind"], "consoleEntryReceived");
    assert_eq!(warning["entry"]["category"], "play");
    assert_eq!(warning["entry"]["level"], "Warning");
    play.render.shutdown();
}

#[test]
fn play_actions_share_lifecycle_renderer_and_dock_effects() {
    let play = controller(Backend::default());
    assert!(play.apply(None, PlayAction::Step).is_err());
    assert!(play.enter(None).unwrap().is_success());
    assert_eq!(play.status().state, PlaySessionState::Playing);
    assert!(play.dock().borrow().is_game_view_visible());
    assert!(play.apply(None, PlayAction::Enter).is_err());
    assert!(play.status().backend_active);
    assert_eq!(play.toggle_pause().unwrap().state, PlaySessionState::Paused);
    assert_eq!(
        play.apply(None, PlayAction::Step).unwrap().state,
        PlaySessionState::Paused
    );
    assert!(play.step(None, 3).unwrap().is_success());
    assert_eq!(play.toggle_pause().unwrap().state, PlaySessionState::Playing);
    // The application API can step while playing; the toolbar step is paused-only.
    assert!(play.step(None, 2).unwrap().is_success());
    assert!(play.apply(None, PlayAction::Step).is_err());
    play.dock().borrow_mut().select_panel(VIEWPORT);
    assert!(play.exit().unwrap().is_success());
    assert!(!play.status().backend_active);
    assert!(play.dock().borrow().is_viewport_visible());
    assert_eq!(
        play.apply(None, PlayAction::Stop).unwrap().state,
        PlaySessionState::Stopped
    );
    assert!(play.enter(None).unwrap().is_success());
    assert!(play.dock().borrow().is_panel_mounted(GAME_VIEW));
    play.exit().unwrap();
    play.render.shutdown();
}

#[test]
fn stop_gives_the_tab_back_to_the_panel_play_replaced() {
    let play = controller(Backend::default());
    play.enter(None).unwrap();
    assert!(play.dock().borrow().is_game_view_visible());
    play.exit().unwrap();
    assert!(play.dock().borrow().is_viewport_visible());
    assert!(!play.dock().borrow().is_game_view_visible());
    play.render.shutdown();
}

#[test]
fn stop_keeps_the_tab_the_user_picked_during_play() {
    let play = controller(Backend::default());
    play.enter(None).unwrap();
    assert!(play.dock().borrow_mut().select_panel(ASSET_PREVIEW));
    play.exit().unwrap();
    assert!(play.dock().borrow().is_asset_preview_visible());
    assert!(!play.dock().borrow().is_viewport_visible());
    play.render.shutdown();
}

#[test]
fn play_stopped_by_the_session_gives_the_tab_back_on_restore() {
    let play = controller(Backend::default());
    play.enter(None).unwrap();
    assert!(!play.restore_tab_after_play());
    // A script build stops Play through the session rather than through Stop,
    // and the session tick gives the tab back.
    play.session.borrow_mut().exit_play_mode().unwrap();
    assert!(play.dock().borrow().is_game_view_visible());
    assert!(play.restore_tab_after_play());
    assert!(play.dock().borrow().is_viewport_visible());
    assert!(!play.restore_tab_after_play());
    play.render.shutdown();
}

#[test]
fn play_begun_on_the_game_view_stops_on_it() {
    let play = controller(Backend::default());
    play.dock().borrow_mut().select_panel(GAME_VIEW);
    play.enter(None).unwrap();
    play.exit().unwrap();
    assert!(play.dock().borrow().is_game_view_visible());
    play.render.shutdown();
}

#[test]
fn failed_enter_and_backend_death_leave_no_active_backend() {
    let play = controller(Backend {
        fail_enter: true,
        ..Default::default()
    });
    let error = play.enter(None).unwrap_err();
    assert!(
        matches!(
            error.play_error(),
            acacia_editor::play::PlayError::Backend(message) if message.contains("entry callback failed")
        ),
        "{error}"
    );
    assert!(!play.status().backend_active);
    assert!(play.status().state.can_enter());
    assert!(play.dock().borrow().is_viewport_visible());
    play.render.shutdown();

    let play = controller(Backend {
        fail_step: true,
        ..Default::default()
    });
    play.enter(None).unwrap();
    play.pause().unwrap();
    assert!(play.apply(None, PlayAction::Step).is_err());
    assert!(!play.status().backend_active);
    assert!(play.status().state.can_enter());
    play.render.shutdown();
}

#[test]
fn an_empty_rebuild_enters_play_but_a_closed_build_service_does_not() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("play-build.acaprj"),
        r#"[project]
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    let play = controller(Backend::default());
    // Keep the in-memory world and backend while giving the build service a
    // project whose script package was disabled after the rebuild prompt.
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("play-build", project.path().to_string_lossy(), "ready");
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(Backend::default()).unwrap();
    *play.session.borrow_mut() = session;
    let (_, logs) = acacia_console::LogCollector::channel();
    let background = BackgroundWorkCoordinator::new(
        logs,
        Some(Box::new(TestWorldView::new(1, 1))),
        &play.session.borrow(),
        Rc::new(crate::project_window::ProjectWindowCoordinator::from_installed_cli()),
    );
    let pending = PendingPlayBuilds {
        native_plugins: BuildRoles::default(),
        scripts: BuildRoles::CLIENT,
    };
    let entry = play.build_then_play(&background, pending, None, None).unwrap();
    assert!(matches!(entry, PlayEntry::Entered(result) if result.is_success()));
    assert!(play.status().backend_active);
    assert!(play.dock().borrow().is_game_view_visible());
    play.exit().unwrap();
    background.shutdown();
    let entry = play.build_then_play(&background, pending, None, None).unwrap();
    let start = entry.into_build().expect("Play did not start");
    assert!(!start.result.is_success());
    assert!(!start.worker_started);
    assert!(!play.status().backend_active);
    assert!(
        start
            .result
            .refresh_hints
            .contains(&acacia_editor::session::EditorRefreshHint::Console)
    );
    play.render.shutdown();
}
#[test]
fn backend_failure_delivers_stop_hooks_once_before_the_edit_notification() {
    for direct_step in [false, true] {
        for began_on_game_view in [false, true] {
            let (play, events, code) = heard_by(Backend {
                fail_step: true,
                ..Default::default()
            });
            if began_on_game_view {
                play.dock().borrow_mut().select_panel(GAME_VIEW);
            }
            play.enter(None).unwrap();
            events.deliver(&play.session);
            code.take();
            if direct_step {
                assert!(play.step(None, 1).is_err());
            } else {
                assert!(play.session.borrow_mut().step_play_at(1, None).is_err());
                assert!(
                    play.restore_tab_after_play(),
                    "pending hooks change the tick even without a replaced tab"
                );
            }
            assert_eq!(
                code.take(),
                ["hook exitingPlayMode in Edit", "hook enteringEditMode in Edit",]
            );
            events.deliver(&play.session);
            assert_eq!(code.take(), [EditorEvent::PlayModeChanged("Edit").to_json()]);
            assert!(!play.restore_tab_after_play());
            play.apply(None, PlayAction::Stop).unwrap();
            events.deliver(&play.session);
            assert!(code.take().is_empty(), "a detected crash finishes the lifecycle once");
            play.render.shutdown();
        }
    }
}

#[test]
fn retrying_an_incomplete_stop_delivers_each_stop_hook_once() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let fail_exit = Arc::new(AtomicBool::new(true));
    let (play, events, code) = heard_by(Backend {
        fail_exit: fail_exit.clone(),
        ..Default::default()
    });
    play.enter(None).unwrap();
    code.take();
    assert!(play.exit().is_err());
    assert_eq!(code.take(), ["hook exitingPlayMode in Playing"]);
    assert_eq!(play.status().state, PlaySessionState::Stopping);
    fail_exit.store(false, Ordering::SeqCst);
    // A clone must share which hooks were already delivered.
    play.clone().exit().unwrap();
    assert_eq!(code.take(), ["hook enteringEditMode in Edit"]);
    play.restore_tab_after_play();
    play.exit().unwrap();
    events.deliver(&play.session);
    let heard = code.take();
    assert_eq!(heard.len(), 1, "{heard:?}");
    let warning: serde_json::Value = serde_json::from_str(&heard[0]).unwrap();
    assert_eq!(warning["kind"], "consoleEntryReceived");
    assert_eq!(warning["entry"]["category"], "play");
    assert_eq!(warning["entry"]["level"], "Warning");
    play.render.shutdown();
}

#[test]
fn the_route_that_enters_play_starts_the_plan_it_names() {
    use acacia_editor_protocol::{
        EditorHostRequest,
        routes::{ApplicationRoute, api},
    };
    let ArenaProject {
        folder: _folder,
        session,
        ..
    } = ArenaProject::playing_through(Backend::default());
    let play = controller_of(session, &Rc::default());
    let (_, logs) = acacia_console::LogCollector::channel();
    let background = BackgroundWorkCoordinator::new(
        logs,
        Some(Box::new(TestWorldView::new(1, 1))),
        &play.session.borrow(),
        Rc::new(crate::project_window::ProjectWindowCoordinator::from_installed_cli()),
    );
    let enter = |request: EditorHostRequest| {
        let outcome = crate::live_routes::dispatch_play_application_route(
            &play,
            &background,
            None,
            ApplicationRoute::EditorApplicationEnterPlayMode,
            &request,
        )
        .unwrap();
        assert_eq!(outcome.work, None, "there is nothing to build");
        outcome.response
    };
    let request = || EditorHostRequest::new(api::EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE);

    let client = enter(request());
    assert_eq!(client.error.unwrap().message, "No world document is loaded to play.");
    let unknown = enter(request().with_argument("plan", "nowhere".into()));
    assert!(unknown.error.unwrap().message.contains("'nowhere'"));
    assert_eq!(play.status().state, PlaySessionState::Stopped);

    let arena = enter(request().with_argument("plan", "arena".into()));
    assert!(arena.is_success(), "{arena:?}");
    let games = play.session.borrow().play_instances();
    assert_eq!(games.iter().map(|game| game.name.as_str()).collect::<Vec<_>>(), ["red"]);
    assert!(play.exit().unwrap().is_success());
    play.render.shutdown();
}
