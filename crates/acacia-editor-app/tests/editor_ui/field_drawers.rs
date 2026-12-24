use super::*;
use acacia_editor::{
    session::EditorSession,
    state::{EditorState, Node},
};
use acacia_editor_host::managed_editor::fixture;

#[path = "field_drawers/project.rs"]
mod project;

/// The drawer `acacia-package-editor-fixture` declares for the project's
/// `drawer_attributes::RangeSlider`.
#[test]
fn linked_drawer_draws_a_rust_field_through_its_attribute_key() {
    draw(true);
}
#[test]
fn csharp_drawer_draws_a_rust_field_through_the_same_attribute_key() {
    draw(false);
}

fn draw(linked: bool) {
    crate::initialize_editor_registry();
    let _turn = managed_session_turn();
    let dirs = project::build(linked);
    let project = dirs[0].path();
    let mut state = EditorState::default();
    state.set_project("Native drawer", project.display().to_string(), "Loaded");
    state.set_nodes(vec![Node::new("turret", "Turret")]);
    state.select_node("turret");
    let mut session = EditorSession::from_state(state);
    assert!(session.reload_native_script_behaviors().is_success());
    let result = session.attach_script_to_node("turret", "drawer_game::Turret");
    assert!(result.is_success(), "{result:?}");
    let (mut app, thread, entity) = if linked {
        let (app, thread, entity) = linked_service_fixture_with(session);
        install_fixture_editor(&thread, project);
        thread
            .handle()
            .with_services(|services| services.sync_component_editor_guis())
            .unwrap();
        (app, thread, entity)
    } else {
        let (app, thread, entity) = service_fixture_with(session);
        let assembly = dirs[1]
            .path()
            .join(format!("bin/Debug/net10.0/{}.dll", fixture::FIXTURE_ASSEMBLY));
        thread
            .handle()
            .with_services(move |services| {
                services
                    .reload_extensions(Some(&assembly))
                    .map(|_| ())
                    .map_err(|error| error.to_string())?;
                services.sync_component_editor_guis();
                Ok::<_, String>(())
            })
            .unwrap()
            .unwrap();
        (app, thread, entity)
    };
    run_until_idle(&mut app);
    let diagnostics = thread
        .handle()
        .with_services(|services| {
            let session = services.session().borrow();
            (
                session.component_editor_sections(),
                session.field_drawers(),
                session.snapshot().script_behaviors,
                session.snapshot().console_entries,
            )
        })
        .unwrap();
    let rows = fields::panel(&thread).rows;
    let gui = rows
        .iter()
        .find(|row| row.editor_kind == "component-gui")
        .unwrap_or_else(|| panic!("the Rust field must show the drawer's GUI: {diagnostics:?}; rows={rows:?}"))
        .clone();
    assert_eq!(gui.value, "assets/editor/Turret.html");
    assert!(
        !rows
            .iter()
            .any(|row| row.component == gui.component && row.field_key == "arc")
    );
    super::component_guis::click_document(&mut app, entity, &gui);
    thread
        .handle()
        .with_services(|services| {
            let mut session = services.session().borrow_mut();
            let arc = |session: &EditorSession| {
                session
                    .snapshot()
                    .nodes
                    .iter()
                    .find(|node| node.id == "turret")
                    .unwrap()
                    .scripts["drawer_game::Turret"]
                    .get("arc")
                    .unwrap()
                    .as_float()
                    .unwrap()
            };
            assert_eq!(arc(&session), 90.0);
            assert!(session.undo().is_success());
            assert_eq!(arc(&session), 0.0);
        })
        .unwrap();
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
