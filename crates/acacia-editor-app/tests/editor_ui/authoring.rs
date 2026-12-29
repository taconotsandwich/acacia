use super::*;
use acacia_editor_host::managed_editor::{NodeCreationDeclaration, presentation::EditorDeclarationSnapshot};
use acacia_editor_ui::authoring::EditorAuthoring;
use acacia_window::WindowMenus;

pub(super) fn install_node(app: &mut App, thread: &SessionThread) {
    let declarations = thread
        .handle()
        .with_services(|services| {
            services
                .managed_editor()
                .borrow_mut()
                .node_creations
                .push(NodeCreationDeclaration {
                    id: "test-node".into(),
                    menu_path: "Create/Test Node".into(),
                    display_name: "Test Node".into(),
                    dimension: "general".into(),
                    components: Vec::new(),
                    icon_id: String::new(),
                    order: 0,
                    placement: "none".into(),
                    command_id: None,
                });
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(app);
}

#[test]
fn node_create_submenu_creates_the_declared_node_and_preserves_undo() {
    let (mut app, thread, entity) = service_fixture();
    thread.handle().command(|session| session.new_world(None)).unwrap();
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
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "undo", false)
    );
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    menus::open(&mut app, entity, "menu-assets");
    let create = menus::point(&app, entity, "menu-assets", Some("submenu:menu-asset-create"));
    click_at(&mut app, create);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let view = views.tree(document);
    let asset_create = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "menu-asset-create").unwrap(),
        )
        .unwrap();
    assert!(view.is_open_popup(asset_create));
    let node_create = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "menu-node-create").unwrap(),
        )
        .unwrap();
    assert!(!view.is_open_popup(node_create));
    drop(views);
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn an_open_native_dialog_blocks_an_already_queued_creation() {
    let (mut app, thread, _) = service_fixture();
    thread.handle().command(|session| session.new_world(None)).unwrap();
    install_node(&mut app, &thread);
    let before = thread.handle().read().snapshot.nodes.clone();
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "node:test-node", false)
    );
    app.world
        .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
        .dialog_open = true;
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    assert!(
        !app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "node:test-node", false)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn extension_commands_stay_enabled_and_removed_commands_cannot_reach_coreclr() {
    use acacia_editor_host::managed_editor::{
        CommandDeclaration, ExtensionProvider, LoadedEditorDeclarations, ManagedEditorDeclarations, MenuItemDeclaration,
    };
    let (mut app, thread, entity) = service_fixture();
    let declarations = thread
        .handle()
        .with_services(|services| {
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    ManagedEditorDeclarations {
                        commands: vec![CommandDeclaration {
                            id: "fixture.command".into(),
                            display_name: "Fixture".into(),
                            category: "Test".into(),
                            description: String::new(),
                        }],
                        menu_items: vec![MenuItemDeclaration {
                            path: "Test/Fixture".into(),
                            command_id: "fixture.command".into(),
                            order: 0,
                        }],
                        ..Default::default()
                    },
                    ExtensionProvider::Linked,
                ))
                .unwrap();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(&mut app);
    // Slint's Managed items have no enabled binding: a command without a
    // handler stays enabled and reports why it cannot run.
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .activate(PRIMARY_WINDOW_ID, "managed:fixture.command", false)
    );
    run_until_idle(&mut app);
    // The item opens a Test menu on the bar, titled with the last segment of
    // its path and no reason appended; the bar shows no other declared menu.
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let width = |name: &str| {
            let title = document.element_handle(&app.world, name).unwrap();
            acacia_ui_mount::presentation_element_rect(&app.world, document, title).map_or(0.0, |rect| rect.width.get())
        };
        assert!(width("menu-declared-bar-0-open") > 0.0, "the Test title shows");
        assert_eq!(width("menu-declared-bar-1-open"), 0.0);
    }
    menus::open(&mut app, entity, "menu-declared-bar-0");
    assert_eq!(
        menu_items::row_text(&app, entity, "menu-declared-bar-0", "managed:fixture.command", "label"),
        "Fixture"
    );
    let point = menus::point(&app, entity, "menu-declared-bar-0", Some("managed:fixture.command"));
    click_at(&mut app, point);
    let error = acacia_editor_ui::authoring::execute("managed:fixture.command", &thread.handle())
        .unwrap()
        .unwrap_err();
    assert!(
        matches!(
            &error,
            acacia_editor_ui::actions::ShellActionError::ExtensionService(source)
                if matches!(
                    source.as_ref(),
                    acacia_editor_host::editor_services::ExtensionServiceError::MissingRustCommandHandler { id }
                        if id == "fixture.command"
                )
        ),
        "{error:?}"
    );
    thread
        .handle()
        .with_services(|services| {
            services
                .install_extensions(LoadedEditorDeclarations::default())
                .unwrap()
        })
        .unwrap();
    let error = acacia_editor_ui::authoring::execute("managed:fixture.command", &thread.handle())
        .unwrap()
        .unwrap_err();
    assert!(
        matches!(
            &error,
            acacia_editor_ui::actions::ShellActionError::ExtensionService(source)
                if matches!(
                    source.as_ref(),
                    acacia_editor_host::editor_services::ExtensionServiceError::CommandNotRegistered { id }
                        if id == "fixture.command"
                )
        ),
        "{error:?}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
