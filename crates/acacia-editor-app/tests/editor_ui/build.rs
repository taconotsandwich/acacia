use super::*;
use acacia_editor::{presentation::build::BuildPanel, session::EditorSession, state::EditorState};
use acacia_editor_ui::{
    dock::{DockAction, EditorDock},
    workflow::EditorWorkflow,
};
use acacia_window::WindowMenus;

fn manifest(root: &std::path::Path, packages: &[&str]) {
    let packages = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        root.join("build.acaprj"),
        format!(
            "[project]\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [{packages}]\n"
        ),
    )
    .unwrap();
}

fn build_fixture(packages: &[&str]) -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    manifest(temp.path(), packages);
    let mut state = EditorState::default();
    state.set_project("Build", temp.path().display().to_string(), "Loaded");
    let (mut app, thread, entity) = service_fixture_with(EditorSession::from_state(state));
    for leaf in &mut app
        .world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
    {
        if leaf.selected_panel == "viewport" {
            leaf.selected_panel = "build".into();
        }
    }
    run_until_idle(&mut app);
    (temp, app, thread, entity)
}

fn enabled(app: &App, entity: acacia_core::Entity, id: &str) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui_mount::presentation_enabled(&app.world, document, document.element_handle(&app.world, id).unwrap())
        .unwrap()
}

fn click(app: &mut App, entity: acacia_core::Entity, id: &str) {
    let point = menus::point(app, entity, id, None);
    click_at(app, point);
}

fn rect(app: &App, entity: acacia_core::Entity, id: &str) -> acacia_ui_api::UIElementRect {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui_mount::presentation_element_rect(&app.world, document, document.element_handle(&app.world, id).unwrap())
        .unwrap()
}

fn popup_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let popup = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "build-target-popup").unwrap(),
        )
        .unwrap();
    acacia_ui_mount::UIWorldViews::new(&app.world)
        .tree(document)
        .is_open_popup(popup)
}

/// The words the platform field shows.
fn platform(app: &App, entity: acacia_core::Entity) -> String {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui_mount::presentation_text(
        &app.world,
        document,
        document.element_handle(&app.world, "build-target-value").unwrap(),
    )
    .unwrap()
}

/// Picks `token` from the platform field's list, as Slint's combo list is
/// clicked: it opens under the field, as wide as the field and at least 120
/// pixels, with a 24 pixel row per target, and closes on the choice.
fn choose_platform(app: &mut App, entity: acacia_core::Entity, token: &str, count: usize) {
    click(app, entity, "build-target");
    assert!(popup_open(app, entity));
    let field = rect(app, entity, "build-target");
    let popup = rect(app, entity, "build-target-popup");
    assert_eq!(popup.x, field.x);
    assert_eq!(popup.y, field.y + field.height.get() + 4.0);
    assert_eq!(popup.width.get(), field.width.get().max(120.0));
    assert_eq!(popup.height.get(), (count as f32 * 24.0 + 2.0).min(260.0));
    let option = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "build-target-options").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(token.into()),
                "build-target-option",
            )
            .unwrap()
    };
    let point = hierarchy::center(app, entity, option);
    click_at(app, point);
    assert!(!popup_open(app, entity));
}

fn run_hint(app: &mut App, entity: acacia_core::Entity) -> Option<String> {
    let run = activity::source(app, entity, "build-player-run").node;
    tooltips::hint(app, entity, run)
}

#[test]
fn platform_choices_and_profiles_update_the_shared_build_settings() {
    let (temp, mut app, thread, entity) = build_fixture(&["acacia-platform-linux", "acacia-platform-web"]);
    let original = std::fs::read(temp.path().join("build.acaprj")).unwrap();
    assert!(
        enabled(&app, entity, "build-player"),
        "{}",
        BuildPanel::from_snapshot(&thread.handle().read().snapshot).error
    );
    assert!(!enabled(&app, entity, "build-player-run"));
    let panel = BuildPanel::from_snapshot(&thread.handle().read().snapshot);
    assert_eq!(
        platform(&app, entity),
        panel.targets[panel.selected_index as usize].label
    );
    assert_eq!(
        run_hint(&mut app, entity).as_deref(),
        Some("Build & Run is unavailable for this target")
    );
    choose_platform(&mut app, entity, "web", panel.targets.len());
    let panel = BuildPanel::from_snapshot(&thread.handle().read().snapshot);
    assert_eq!(panel.targets[panel.selected_index as usize].token, "web");
    assert_eq!(
        platform(&app, entity),
        panel.targets[panel.selected_index as usize].label
    );
    assert!(enabled(&app, entity, "build-player-run"));
    assert_eq!(
        run_hint(&mut app, entity).as_deref(),
        Some("Build and launch the selected target")
    );
    click(&mut app, entity, "build-release");
    assert!(thread.handle().read().snapshot.presentation.build.release);
    app.world.resource_mut::<EditorWorkflow>().is_building = true;
    run_until_idle(&mut app);
    for id in [
        "build-target",
        "build-dev",
        "build-release",
        "build-player",
        "build-player-run",
    ] {
        assert!(!enabled(&app, entity, id), "{id} during build");
    }
    click(&mut app, entity, "build-dev");
    assert!(thread.handle().read().snapshot.presentation.build.release);
    app.world.resource_mut::<EditorWorkflow>().is_building = false;
    run_until_idle(&mut app);
    click(&mut app, entity, "build-dev");
    assert!(!thread.handle().read().snapshot.presentation.build.release);
    assert_eq!(std::fs::read(temp.path().join("build.acaprj")).unwrap(), original);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn build_menu_opens_the_panel_and_build_failures_use_the_shared_error_state() {
    let (temp, mut app, thread, entity) = build_fixture(&["acacia-platform-linux", "acacia-platform-web"]);
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "open-build", false),
        "{}",
        BuildPanel::from_snapshot(&thread.handle().read().snapshot).error
    );
    run_until_idle(&mut app);
    let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    assert!(
        matches!(&requests[..], [request] if request.window == 0 && matches!(&request.action, DockAction::Select(panel) if panel == "build"))
    );
    thread
        .handle()
        .command(|session| session.set_build_target("web"))
        .unwrap();
    manifest(temp.path(), &["acacia-platform-linux"]);
    run_until_idle(&mut app);
    click(&mut app, entity, "build-player");
    let snapshot = thread.handle().read();
    assert!(
        snapshot
            .snapshot
            .presentation
            .build
            .error
            .contains("'web' is not enabled")
    );
    assert!(!app.world.resource::<EditorWorkflow>().is_building);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    assert!(
        acacia_ui_mount::presentation_text(
            &app.world,
            document,
            document.element_handle(&app.world, "build-error").unwrap(),
        )
        .unwrap()
        .contains("'web' is not enabled")
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn missing_platform_packages_leave_an_explanation_and_disable_build_actions() {
    let (_temp, mut app, thread, entity) = build_fixture(&[]);
    for id in ["build-target", "build-player", "build-player-run"] {
        assert!(!enabled(&app, entity, id), "{id} without targets");
    }
    assert_eq!(platform(&app, entity), "No platform targets enabled");
    assert!(
        !app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "open-build", false)
    );
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    assert!(
        acacia_ui_mount::presentation_text(
            &app.world,
            document,
            document.element_handle(&app.world, "build-error").unwrap(),
        )
        .unwrap()
        .contains("No platform build targets")
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's footer is a row aligned to its end: the status text sits just
/// before Build & Run instead of filling the row from the left.
#[test]
fn the_build_footer_status_sits_against_its_buttons_like_slint() {
    let (_temp, mut app, thread, entity) = build_fixture(&["acacia-platform-linux"]);
    app.world.resource_mut::<EditorWorkflow>().is_building = true;
    run_until_idle(&mut app);
    let panel = rect(&app, entity, "build-panel");
    let status = rect(&app, entity, "build-status");
    let run = rect(&app, entity, "build-player-run");
    let gap = run.x - (status.x + status.width.get());
    assert!((gap - 6.0).abs() < 0.5, "{status:?} {run:?}");
    // The footer's border and padding put its first child 8 px in.
    assert!(
        status.x > panel.x + 8.0 + 1.0,
        "the status fills the row from the left: {panel:?} {status:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn the_build_panel_shows_when_a_player_build_is_waiting_for_imports() {
    let (_temp, mut app, thread, entity) = build_fixture(&["acacia-platform-linux"]);
    let job = thread
        .handle()
        .with_session(|session| {
            let job = session.enqueue_job(
                acacia_editor::session::EditorJobKind::Custom("PlatformBuild".into()),
                "Build Linux (dev)",
            );
            session.start_job(job);
            session.update_job_progress(job, 0, "Waiting for background imports.");
            job
        })
        .unwrap();
    app.world.resource_mut::<EditorWorkflow>().is_building = true;
    run_until_idle(&mut app);
    let status = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::presentation_text(
            &app.world,
            document,
            document.element_handle(&app.world, "build-status").unwrap(),
        )
        .unwrap()
    };
    assert_eq!(status(&app), "Waiting for background imports.");
    thread
        .handle()
        .with_session(move |session| {
            session.update_job_progress(job, 0, "Building player.");
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(status(&app), "Building player.");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
