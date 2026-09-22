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
    std::fs::write(root.join("acacia.toml"), format!("[project]\nname = \"build\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [{packages}]\n")).unwrap();
}

fn build_fixture(
    packages: &[&str],
) -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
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
    settle(&mut app);
    (temp, app, thread, entity)
}

fn enabled(app: &App, entity: acacia_core::Entity, id: &str) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui::presentation_enabled(document, document.element_handle(id).unwrap()).unwrap()
}

fn click(app: &mut App, entity: acacia_core::Entity, id: &str) {
    let point = menus::point(app, entity, id, None);
    click_at(app, point);
}

#[test]
fn platform_choices_and_profiles_update_the_shared_build_settings() {
    let (temp, mut app, thread, entity) =
        build_fixture(&["acacia-platform-linux", "acacia-platform-web"]);
    let original = std::fs::read(temp.path().join("acacia.toml")).unwrap();
    assert!(
        enabled(&app, entity, "build-player"),
        "{}",
        BuildPanel::from_snapshot(&thread.handle().read().snapshot).error
    );
    assert!(!enabled(&app, entity, "build-player-run"));
    click(&mut app, entity, "build-target");
    viewport::keys(&mut app, &[("End", true), ("End", false)]);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    let panel = BuildPanel::from_snapshot(&thread.handle().read().snapshot);
    assert_eq!(panel.targets[panel.selected_index as usize].token, "web");
    assert!(enabled(&app, entity, "build-player-run"));
    click(&mut app, entity, "build-release");
    assert!(thread.handle().read().snapshot.presentation.build.release);
    app.world.resource_mut::<EditorWorkflow>().is_building = true;
    settle(&mut app);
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
    settle(&mut app);
    click(&mut app, entity, "build-dev");
    assert!(!thread.handle().read().snapshot.presentation.build.release);
    assert_eq!(
        std::fs::read(temp.path().join("acacia.toml")).unwrap(),
        original
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn build_menu_opens_the_panel_and_build_failures_use_the_shared_error_state() {
    let (temp, mut app, thread, entity) =
        build_fixture(&["acacia-platform-linux", "acacia-platform-web"]);
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "open-build", false),
        "{}",
        BuildPanel::from_snapshot(&thread.handle().read().snapshot).error
    );
    settle(&mut app);
    let requests = std::mem::take(&mut app.world.resource_mut::<EditorDock>().requests);
    assert!(
        matches!(&requests[..], [request] if request.window == 0 && matches!(&request.action, DockAction::Select(panel) if panel == "build"))
    );
    thread
        .handle()
        .command(|session| session.set_build_target("web"))
        .unwrap();
    manifest(temp.path(), &["acacia-platform-linux"]);
    settle(&mut app);
    click(&mut app, entity, "build-player");
    let snapshot = thread.handle().read();
    assert!(snapshot
        .snapshot
        .presentation
        .build
        .error
        .contains("'web' is not enabled"));
    assert!(!app.world.resource::<EditorWorkflow>().is_building);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    assert!(acacia_ui::presentation_text(
        document,
        document.element_handle("build-error").unwrap()
    )
    .unwrap()
    .contains("'web' is not enabled"));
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
    assert!(!app.world.resource_mut::<WindowMenus>().activate(
        PRIMARY_WINDOW_ID,
        "open-build",
        false
    ));
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    assert!(acacia_ui::presentation_text(
        document,
        document.element_handle("build-error").unwrap()
    )
    .unwrap()
    .contains("No platform build targets"));
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
