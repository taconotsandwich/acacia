//! The toolbar's switch between both roles, a server and a client, which dims
//! what a game of that role would not load.

use acacia_binary::Value;
use acacia_editor::state::{EditorState, Node};

use super::*;

const LEVEL: &str = "00000000-0000-0000-0000-000000000001";
const SPAWNER: &str = "00000000-0000-0000-0000-000000000002";
const POINT: &str = "00000000-0000-0000-0000-000000000003";
const ONLY_SERVER: &str = "Not loaded by the client: this node is only in the server.";

/// Level holds Spawner, which is only in the server and holds Point.
fn level() -> (App, SessionThread, Entity) {
    crate::initialize_editor_registry();
    let role = [("role".to_owned(), Value::String("server".to_owned()))];
    let mut spawner = Node::new(SPAWNER, "Spawner").with_parent_id(Some(LEVEL.to_owned()));
    spawner
        .components
        .insert("NodeRole".to_owned(), Value::Table(role.into()));
    let mut editor = EditorState::default();
    editor.new_world("assets/worlds/main.acacia");
    editor.set_nodes(vec![
        Node::new(LEVEL, "Level"),
        spawner,
        Node::new(POINT, "Point").with_parent_id(Some(SPAWNER.to_owned())),
    ]);
    let (mut app, thread, entity) = service_fixture_with(acacia_editor::session::EditorSession::from_state(editor));
    run_until_idle(&mut app);
    (app, thread, entity)
}

fn choose(app: &mut App, entity: Entity, role: &str) {
    let radio = named(app, entity, &format!("hierarchy-role-{role}"));
    let point = middle(rect(app, entity, radio));
    click_at(app, point);
    run_until_idle(app);
}

/// Which of Both, Server and Client the switch shows as chosen, and whether
/// each can be pressed.
fn switch(app: &App, entity: Entity) -> [(bool, bool); 3] {
    ["any", "server", "client"].map(|role| {
        let radio = named(app, entity, &format!("hierarchy-role-{role}"));
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        (
            acacia_ui_mount::presentation_checked(&app.world, document, radio).unwrap(),
            acacia_ui_mount::presentation_enabled(&app.world, document, radio).unwrap(),
        )
    })
}

fn has_class(app: &App, entity: Entity, element: Entity, class: &str) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .classes_at(&app.world, document.resolve(&app.world, element).unwrap())
        .iter()
        .any(|held| held == class)
}

/// Whether the rows of Level, Spawner and Point are dimmed.
fn dimmed(app: &App, entity: Entity) -> [bool; 3] {
    [LEVEL, SPAWNER, POINT].map(|key| has_class(app, entity, item(app, entity, key, "hierarchy-label"), "inactive"))
}

#[test]
fn the_role_switch_dims_what_a_client_would_not_load() {
    let (mut app, thread, entity) = level();
    assert_eq!(switch(&app, entity), [(true, true), (false, true), (false, true)]);
    assert_eq!(dimmed(&app, entity), [false; 3]);

    choose(&mut app, entity, "client");
    assert_eq!(
        thread.handle().read().snapshot.presentation.hierarchy.role.as_str(),
        "client"
    );
    assert_eq!(switch(&app, entity), [(false, true), (false, true), (true, true)]);
    assert_eq!(dimmed(&app, entity), [false, true, true]);
    for (key, words) in [
        (LEVEL, None),
        (SPAWNER, Some(ONLY_SERVER)),
        (
            POINT,
            Some("Not loaded by the client: node 'Spawner' above it is only in the server."),
        ),
    ] {
        let label = item(&app, entity, key, "hierarchy-label");
        assert_eq!(tooltips::hint(&mut app, entity, label).as_deref(), words, "{key}");
    }

    let point = middle(row(&app, entity, SPAWNER));
    click_at(&mut app, point);
    assert_eq!(selected(&thread), [SPAWNER], "a dimmed row is still selected");

    choose(&mut app, entity, "server");
    assert_eq!(
        thread.handle().read().snapshot.presentation.hierarchy.role.as_str(),
        "server"
    );
    assert_eq!(switch(&app, entity), [(false, true), (true, true), (false, true)]);
    assert_eq!(dimmed(&app, entity), [false; 3]);

    choose(&mut app, entity, "any");
    assert_eq!(
        thread.handle().read().snapshot.presentation.hierarchy.role.as_str(),
        "any"
    );
    assert_eq!(switch(&app, entity), [(true, true), (false, true), (false, true)]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn the_role_switch_names_its_choices_and_says_what_it_does() {
    let (mut app, thread, entity) = level();
    let roles = named(&app, entity, "hierarchy-roles");
    assert_eq!(
        tooltips::hint(&mut app, entity, roles).as_deref(),
        Some("Dims what a server or a client would not load.")
    );
    let [filter_x, filter_y, filter_width, _] = rect(&app, entity, named(&app, entity, "hierarchy-filter"));
    let [x, y, _, height] = rect(&app, entity, roles);
    assert!(x >= filter_x + filter_width, "the switch follows the filter field");
    assert_eq!([y, height], [filter_y, 22.0]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn the_inspector_dims_every_section_of_a_node_the_viewed_role_does_not_load() {
    let (mut app, thread, entity) = level();
    thread.handle().command(|session| session.select_node(SPAWNER)).unwrap();
    run_until_idle(&mut app);
    let titles = |app: &App| {
        fields::panel(&thread)
            .rows
            .iter()
            .filter(|row| row.editor_kind == "section-header")
            .map(|row| {
                (
                    has_class(app, entity, fields::element(app, entity, row, "field-title"), "dim"),
                    fields::element(app, entity, row, "field-fold"),
                )
            })
            .collect::<Vec<_>>()
    };
    let both = titles(&app);
    assert!(!both.is_empty());
    assert!(both.iter().all(|(dim, _)| !dim));
    assert_eq!(tooltips::hint(&mut app, entity, both[0].1), None);

    choose(&mut app, entity, "client");
    let client = titles(&app);
    assert_eq!(client.len(), both.len());
    assert!(client.iter().all(|(dim, _)| *dim));
    assert_eq!(
        tooltips::hint(&mut app, entity, client[0].1).as_deref(),
        Some(ONLY_SERVER)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn the_picker_of_a_game_stands_in_for_the_role_switch_and_the_choice_comes_back() {
    let (mut app, thread, entity) = level();
    let shown = |app: &App| ["hierarchy-roles", "hierarchy-games"].map(|id| transport::state(app, entity, id).0);
    assert_eq!(shown(&app), [true, false]);
    choose(&mut app, entity, "client");
    thread
        .handle()
        .with_session(|session| {
            session.install_play_backend(transport::Backend::default()).unwrap();
            assert!(session.enter_play_mode().unwrap().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(shown(&app), [false, true]);
    assert!(
        world_hierarchy_rows(&thread.handle().read().snapshot)
            .iter()
            .all(|row| row.outside_role.is_none())
    );

    thread
        .handle()
        .with_session(|session| assert!(session.exit_play_mode().unwrap().is_success()))
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(shown(&app), [true, false]);
    assert_eq!(switch(&app, entity), [(false, true), (false, true), (true, true)]);
    assert_eq!(dimmed(&app, entity), [false, true, true]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
