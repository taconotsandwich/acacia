use super::*;
use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};

fn begin(app: &mut App, entity: acacia_core::Entity) {
    menus::open(app, entity, "menu-file");
    let point = menus::point(app, entity, "menu-file", Some("new-project"));
    click_at(app, point);
}

fn type_name(app: &mut App, entity: acacia_core::Entity, value: &str) {
    let source = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle("new-project-name").unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(field).unwrap())
    };
    type_field(app, entity, &source, value);
}

#[test]
fn new_project_cancel_discards_the_form_without_changing_the_document() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .command(|session| session.new_world(None))
        .unwrap();
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    settle(&mut app);
    let before = thread.handle().read().snapshot;
    begin(&mut app, entity);
    assert!(app.world.resource::<EditorPlatform>().new_project.open);
    type_name(&mut app, entity, "uncreated-project");
    assert_eq!(
        app.world.resource::<EditorPlatform>().new_project.name,
        "uncreated-project"
    );
    assert!(!app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .activate(PRIMARY_WINDOW_ID, "undo", false));
    let cancel = menus::point(&app, entity, "new-project-cancel", None);
    click_at(&mut app, cancel);
    let platform = app.world.resource::<EditorPlatform>();
    assert!(!platform.new_project.open);
    assert!(platform.requests.is_empty());
    drop(platform);
    assert_eq!(thread.handle().read().snapshot.nodes, before.nodes);
    begin(&mut app, entity);
    assert!(app
        .world
        .resource::<EditorPlatform>()
        .new_project
        .name
        .is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn project_confirm_submits_one_draft_and_locks_the_form_until_completion() {
    let (mut app, thread, entity) = fixture();
    begin(&mut app, entity);
    type_name(&mut app, entity, "new-game");
    let confirm = menus::point(&app, entity, "new-project-confirm", None);
    click_at(&mut app, confirm);
    click_at(&mut app, confirm);
    let platform = app.world.resource::<EditorPlatform>();
    assert!(platform.dialog_open);
    assert!(
        matches!(platform.requests.as_slice(), [PlatformRequest::CreateProject(draft)] if draft.name == "new-game")
    );
    drop(platform);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
