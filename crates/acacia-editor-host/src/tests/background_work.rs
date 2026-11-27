use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::viewport_contract::ViewportRenderer;
use acacia_console::{LogCollector, LogEntry, LogLevel, LogSource};
use acacia_editor::recent::LauncherService;

#[path = "background_work/build_imports.rs"]
mod build_imports;
#[path = "background_work/requested_imports.rs"]
mod requested_imports;

/// A session whose recents live in `temp`, so a recents file on the machine
/// running the tests cannot reach it.
fn isolated_session(temp: &tempfile::TempDir) -> EditorSession {
    EditorSession::new().with_launcher(LauncherService::with_recents_path(
        temp.path().join("recent-projects.toml"),
    ))
}

#[test]
fn idle_background_work_builds_no_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let mut session = isolated_session(&temp);
    let builds = EditorSession::snapshot_builds();
    let (_sender, receiver) = LogCollector::channel();
    let background = BackgroundWorkCoordinator::new(
        receiver,
        Some(Box::new(ViewportRenderer::new_without_gpu(1, 1))),
        &session,
        Rc::new(ProjectWindowCoordinator::from_current_process().unwrap()),
    );
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
        }),
        0,
    );
    let thumbnails = ThumbnailCache::new(|image| image);
    let start = Instant::now();

    // Each tick is due for the asset rescan; the first one also refills
    // the thumbnail queue.
    for scan in 1..=3 {
        let idle = background.tick(
            &mut session,
            &render,
            &thumbnails,
            start + IMPORT_ACTION_SCAN_INTERVAL * scan,
        );
        assert!(idle.refresh_hints.is_empty());
    }

    assert_eq!(
        EditorSession::snapshot_builds(),
        builds,
        "rescanning the assets reads them from the session"
    );
}

#[test]
fn ticks_budget_log_delivery_and_shutdown_closes_every_work_entry_point() {
    let temp = tempfile::tempdir().unwrap();
    let mut session = isolated_session(&temp);
    let (sender, receiver) = LogCollector::channel();
    let background = BackgroundWorkCoordinator::new(
        receiver,
        Some(Box::new(ViewportRenderer::new_without_gpu(1, 1))),
        &session,
        Rc::new(ProjectWindowCoordinator::from_current_process().unwrap()),
    );
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
        }),
        0,
    );
    let thumbnails = ThumbnailCache::new(|image| image);
    for id in 0..300 {
        sender.send(LogEntry {
            id,
            timestamp_ms: 0.0,
            frame_number: 0,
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
    let start = background.start_script_build(&mut session, true);
    assert!(!start.result.is_success());
    assert!(!start.worker_started);
    assert!(session.jobs().is_empty());
    let closed = background.tick(&mut session, &render, &thumbnails, now);
    assert!(!closed.builds.enter_play);
    assert!(closed.refresh_hints.is_empty());
}

#[test]
fn an_asset_imported_again_reaches_the_asset_postprocessors_once() {
    let temp = tempfile::tempdir().unwrap();
    let (_sender, receiver) = LogCollector::channel();
    let background = BackgroundWorkCoordinator::new(
        receiver,
        Some(Box::new(ViewportRenderer::new_without_gpu(1, 1))),
        &isolated_session(&temp),
        Rc::new(ProjectWindowCoordinator::from_current_process().unwrap()),
    );
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
        }),
        0,
    );
    let thumbnails = ThumbnailCache::new(|image| image);
    let id = acacia_core::AssetId::new();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_assets(vec![
        acacia_editor::state::AssetEntry::new(
            id.to_string(),
            "changed.test",
            "TestAsset",
            "assets/changed.test",
        )
        .with_import_action_sha256("imported"),
    ]);
    let mut session = EditorSession::from_state(state).with_launcher(
        LauncherService::with_recents_path(temp.path().join("recent-projects.toml")),
    );
    let start = Instant::now();

    let imported = background.tick(
        &mut session,
        &render,
        &thumbnails,
        start + IMPORT_ACTION_SCAN_INTERVAL,
    );
    let idle = background.tick(
        &mut session,
        &render,
        &thumbnails,
        start + IMPORT_ACTION_SCAN_INTERVAL * 2,
    );

    assert_eq!(imported.imported_assets.changed_ids(), [id]);
    assert!(imported.imported_assets.removed_ids().is_empty());
    assert!(idle.imported_assets.is_empty());
}

/// A session on a project in `temp` that enables the platform build and
/// only the web target.
fn web_project_session(temp: &tempfile::TempDir) -> EditorSession {
    let root = temp.path().join("project");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = \"build\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-platform-build\", \"acacia-platform-web\"]\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Build", root.display().to_string(), "Loaded");
    EditorSession::from_state(state).with_launcher(LauncherService::with_recents_path(
        temp.path().join("recent-projects.toml"),
    ))
}

#[test]
fn preprocess_runs_before_the_player_build_and_a_throw_fails_it() {
    let temp = tempfile::tempdir().unwrap();
    let session = Rc::new(RefCell::new(web_project_session(&temp)));
    let (_sender, receiver) = LogCollector::channel();
    let background = BackgroundWorkCoordinator::new(
        receiver,
        Some(Box::new(ViewportRenderer::new_without_gpu(1, 1))),
        &session.borrow(),
        Rc::new(ProjectWindowCoordinator::from_current_process().unwrap()),
    );
    let events = EditorEvents::default();
    let code = crate::editor_events::tests::Recorder::new(&session);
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
    assert_eq!(
        heard,
        [serde_json::json!({
            "stage": "preprocess",
            "build": PlayerBuild::new(acacia_engine_packages::platform_build_target("web").unwrap(), "dev").to_json(),
            "jobs": 0,
        })],
        "the preprocessors run before the build has a job, with no session borrow \
         held, and a build they fail is never said to start"
    );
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
            viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
        }),
        0,
    );
    let thumbnails = ThumbnailCache::new(|image| image);
    let tick = background.tick(
        &mut session.borrow_mut(),
        &render,
        &thumbnails,
        Instant::now(),
    );
    assert!(
        tick.builds.player_builds.is_empty(),
        "a build that never started has no postprocessors to run"
    );
}
#[path = "background_work/script_refresh.rs"]
mod script_refresh;

#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[path = "background_work/package_extensions.rs"]
mod package_extensions;
