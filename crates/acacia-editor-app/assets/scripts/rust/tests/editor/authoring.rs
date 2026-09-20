use super::*;
use acacia_editor_host::managed_editor::{
    presentation::EditorDeclarationSnapshot, NodeCreationDeclaration,
};
use acacia_editor_ui::authoring::EditorAuthoring;
use acacia_window::WindowMenus;

pub(super) fn install_node(app: &mut App, thread: &SessionThread) {
    let declarations =
        thread
            .handle()
            .with_services(|services| {
                services.managed_editor().borrow_mut().node_creations.push(
                    NodeCreationDeclaration {
                        id: "test-node".into(),
                        menu_path: "Create/Test Node".into(),
                        display_name: "Test Node".into(),
                        dimension: "general".into(),
                        components: Vec::new(),
                        icon_id: String::new(),
                        order: 0,
                        placement: String::new(),
                    },
                );
                EditorDeclarationSnapshot::from_services(services)
            })
            .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    settle(app);
}

#[test]
fn node_create_submenu_creates_the_declared_node_and_preserves_undo() {
    let (mut app, thread, entity) = service_fixture();
    thread
        .handle()
        .command(|session| session.new_world(None))
        .unwrap();
    install_node(&mut app, &thread);
    let before = thread.handle().read().snapshot.nodes.clone();
    menus::open(&mut app, entity, "menu-node");
    let create = menus::point(&app, entity, "menu-node", Some("submenu:menu-node-create"));
    click_at(&mut app, create);
    let node = menus::point(&app, entity, "menu-node-create", Some("node:test-node"));
    click_at(&mut app, node);
    let after = thread.handle().read().snapshot;
    assert_eq!(after.nodes.len(), before.len() + 1);
    assert_eq!(after.selected_node_name, "Test Node");
    assert!(app
        .world
        .resource_mut::<WindowMenus>()
        .activate(PRIMARY_WINDOW_ID, "undo", false));
    settle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    menus::open(&mut app, entity, "menu-assets");
    let create = menus::point(
        &app,
        entity,
        "menu-assets",
        Some("submenu:menu-asset-create"),
    );
    click_at(&mut app, create);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    assert!(document.view().is_open_popup(
        document
            .resolve(document.element_handle("menu-asset-create").unwrap())
            .unwrap()
    ));
    assert!(!document.view().is_open_popup(
        document
            .resolve(document.element_handle("menu-node-create").unwrap())
            .unwrap()
    ));
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_rebuild_prompt_blocks_an_already_queued_creation() {
    let (mut app, thread, _) = service_fixture();
    thread
        .handle()
        .command(|session| session.new_world(None))
        .unwrap();
    install_node(&mut app, &thread);
    let before = thread.handle().read().snapshot.nodes.clone();
    assert!(app.world.resource_mut::<WindowMenus>().activate(
        PRIMARY_WINDOW_ID,
        "node:test-node",
        false
    ));
    app.world
        .resource_mut::<acacia_editor_ui::workflow::EditorWorkflow>()
        .rebuild = Some(("Rebuild".into(), "Scripts changed".into()));
    settle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    assert!(!app.world.resource_mut::<WindowMenus>().activate(
        PRIMARY_WINDOW_ID,
        "node:test-node",
        false
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
