use super::*;
use crate::launcher::tests::launcher_in;
use crate::render_coordinator::VisibleRenderers;
use crate::test_support::world_view::TestWorldView;
use acacia_console::{LogCollector, LogEntry, LogLevel, LogSource};
use std::time::Duration;

#[path = "background_work/build_imports.rs"]
mod build_imports;
#[path = "background_work/due.rs"]
mod due;
#[path = "background_work/requested_imports.rs"]
mod requested_imports;

/// A session whose launcher keeps its files in `temp`, away from the
/// projects of the user who runs the tests.
fn isolated_session(temp: &tempfile::TempDir) -> EditorSession {
    crate::initialize_editor_registry();
    EditorSession::new().with_launcher(launcher_in(&temp.path().join("user")))
}

#[test]
fn idle_background_work_builds_no_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let mut session = isolated_session(&temp);
    let builds = EditorSession::snapshot_builds();
    let (_sender, receiver) = LogCollector::channel();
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
    let thumbnails = ThumbnailCache::new(|image| image);
    let start = Instant::now();

    // The first tick reads initial file facts and refills the thumbnail
    // queue; later ticks at rest do nothing and schedule no timer.
    for step in 1..=3 {
        let at = start + std::time::Duration::from_millis(400) * step;
        let idle = background.tick(&mut session, &render, &thumbnails, at);
        assert!(idle.refresh_hints.is_empty());
        assert_eq!(background.due(at), None);
    }

    assert_eq!(
        EditorSession::snapshot_builds(),
        builds,
        "background work reads the session without a snapshot"
    );
}

#[test]
fn ticks_budget_log_delivery_and_shutdown_closes_every_work_entry_point() {
    let temp = tempfile::tempdir().unwrap();
    let mut session = isolated_session(&temp);
    let (sender, receiver) = LogCollector::channel();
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
    let thumbnails = ThumbnailCache::new(|image| image);
    for id in 0..300 {
        sender.send(LogEntry {
            id,
            timestamp_ms: 0.0,
            frame_number: None,
            level: LogLevel::Log,
            category: "background-test".into(),
            message: format!("entry-{id}").into(),
            source: LogSource::Engine,
            stack_trace: None,
            context_entity: None,
        });
    }
    let now = Instant::now();
    let first = background.tick(&mut session, &render, &thumbnails, now);
    assert!(first.refresh_hints.contains(&EditorRefreshHint::Console));
    assert_eq!(
        session
            .snapshot()
            .console_entries
            .iter()
            .filter(|e| e.source == "background-test")
            .count(),
        256
    );
    background.tick(&mut session, &render, &thumbnails, now);
    assert_eq!(
        session
            .snapshot()
            .console_entries
            .iter()
            .filter(|e| e.source == "background-test")
            .count(),
        300
    );
    let idle = background.tick(&mut session, &render, &thumbnails, now);
    assert!(idle.refresh_hints.is_empty());
    background.shutdown();
    background.shutdown();
    assert!(!background.is_building());
    let start = background.start_script_build(&mut session, BuildRoles::CLIENT, true);
    assert!(!start.result.is_success());
    assert!(!start.worker_started);
    assert!(session.jobs().is_empty());
    let closed = background.tick(&mut session, &render, &thumbnails, now);
    assert!(!closed.builds.enter_play);
    assert!(closed.refresh_hints.is_empty());
}

#[test]
fn an_asset_imported_again_reaches_the_asset_postprocessors_once() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let (_sender, receiver) = LogCollector::channel();
    let background = BackgroundWorkCoordinator::new(
        receiver,
        Some(Box::new(TestWorldView::new(1, 1))),
        &isolated_session(&temp),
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
    let thumbnails = ThumbnailCache::new(|image| image);
    let id = acacia_core::AssetId::new();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        acacia_editor::state::AssetEntry::new(id.to_string(), "changed.test", "TestAsset", "assets/changed.test")
            .with_import_action_sha256("imported"),
    ]);
    let mut session = EditorSession::from_state(state).with_launcher(launcher_in(&temp.path().join("user")));
    let start = Instant::now();

    // The list moved since the tracker last compared it, so the next tick
    // finds the change without waiting for any interval.
    let imported = background.tick(&mut session, &render, &thumbnails, start);
    let idle = background.tick(&mut session, &render, &thumbnails, start);

    assert_eq!(imported.imported_assets.changed_ids(), [id]);
    assert!(imported.imported_assets.removed_ids().is_empty());
    assert!(idle.imported_assets.is_empty());
}

/// A session on a project in `temp` that enables the platform build and
/// only the web target.
fn web_project_session(temp: &tempfile::TempDir) -> EditorSession {
    crate::initialize_editor_registry();
    let root = temp.path().join("project");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("build.acaprj"),
        "[project]\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-platform-build\", \"acacia-platform-web\"]\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Build", root.display().to_string(), "Loaded");
    EditorSession::from_state(state).with_launcher(launcher_in(&temp.path().join("user")))
}

#[test]
fn preprocess_runs_before_the_player_build_and_a_throw_fails_it() {
    let temp = tempfile::tempdir().unwrap();
    let session = Rc::new(RefCell::new(web_project_session(&temp)));
    let (_sender, receiver) = LogCollector::channel();
    let background = BackgroundWorkCoordinator::new(
        receiver,
        Some(Box::new(TestWorldView::new(1, 1))),
        &session.borrow(),
        Rc::new(ProjectWindowCoordinator::from_installed_cli()),
    );
    let events = EditorEvents::default();
    let code = crate::test_support::editor_events::Recorder::new(&session);
    let refusal = "Build preprocessor Studio.Sign failed: no signing key";
    code.fail_builds(&[refusal]);
    events.connect(code.clone(), &session.borrow());

    let start = background.start_player_build(&session, &events, false);
    events.deliver(&session);

    let heard: Vec<serde_json::Value> = code
        .take()
        .iter()
        .map(|json| serde_json::from_str(json).unwrap())
        .collect();
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert_eq!(
        heard[0],
        serde_json::json!({
            "stage": "preprocess",
            "build": PlayerBuild::new(acacia_engine_packages::platform_build_target("web").unwrap(), "dev").to_json(),
            "jobs": 0,
        }),
        "the preprocessors run before the build has a job, with no session borrow \
         held, and a build they fail is never said to start"
    );
    assert_eq!(heard[1]["kind"], "consoleEntryReceived");
    assert_eq!(heard[1]["entry"]["category"], "build");
    assert_eq!(heard[1]["entry"]["level"], "Error");
    assert_eq!(heard[1]["entry"]["message"], refusal);
    assert!(!start.result.is_success());
    assert_eq!(start.result.message, refusal);
    assert_eq!(start.job_id, None);
    assert!(!start.worker_started);
    assert!(!background.is_building());
    {
        let session = session.borrow();
        assert!(session.jobs().is_empty());
        assert!(
            session
                .snapshot()
                .console_entries
                .iter()
                .any(|entry| entry.source == "build" && entry.message == refusal)
        );
        assert_eq!(session.presentation().build.error, refusal);
    }

    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    let thumbnails = ThumbnailCache::new(|image| image);
    let tick = background.tick(&mut session.borrow_mut(), &render, &thumbnails, Instant::now());
    assert!(
        tick.builds.player_builds.is_empty(),
        "a build that never started has no postprocessors to run"
    );
}
#[path = "background_work/script_refresh.rs"]
mod script_refresh;
