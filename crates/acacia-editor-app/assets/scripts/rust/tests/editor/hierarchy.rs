use super::*;

fn roots(thread: &SessionThread) -> (String, String) {
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let first = session.snapshot().selected_node_id;
            session.clear_selection();
            assert!(session.create_node().is_success());
            (first, session.snapshot().selected_node_id)
        })
        .unwrap()
}

fn source(
    app: &App,
    entity: acacia_core::Entity,
    key: &str,
    local: &str,
) -> acacia_ui::UiActionSource {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document
        .collection_item_handle(
            document.element_handle("hierarchy").unwrap(),
            &acacia_ui::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap();
    acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
}

fn center(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UiElementId) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui::presentation_element_rect(&app.world, document, element).unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

fn context(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let source = source(app, entity, key, "hierarchy-row");
    let point = center(app, entity, source.element);
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &["RightButton"]);
    app.update();
    pointer_frame(app, point, false);
    settle(app);
}

fn command(app: &mut App, entity: acacia_core::Entity, id: &str) {
    let key = if id == "hierarchy-create" {
        "submenu:hierarchy-create-menu"
    } else {
        id
    };
    let point = menus::point(app, entity, "hierarchy-menu", Some(key));
    click_at(app, point);
}

#[test]
fn native_hierarchy_menu_uses_the_captured_selection_and_rejects_stale_results() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = roots(&thread);
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .set_native(true);
    settle(&mut app);
    let before = thread.handle().read().snapshot.nodes.len();
    context(&mut app, entity, &first);
    let request = app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    assert_eq!(request.window, PRIMARY_WINDOW_ID);
    assert_eq!(request.menu.id, "hierarchy-menu");
    assert!(request.menu.item("hierarchy-duplicate").unwrap().enabled);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert!(!document.view().is_open_popup(
            document
                .resolve(document.element_handle("hierarchy-menu").unwrap())
                .unwrap()
        ));
    }
    assert!(app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .finish_context(
            request.window,
            request.id,
            Ok(Some("hierarchy-duplicate".into()))
        ));
    settle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), before + 1);
    thread.handle().command(|session| session.undo()).unwrap();
    settle(&mut app);
    context(&mut app, entity, &first);
    let request = app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    thread
        .handle()
        .command(move |session| session.select_node(&second))
        .unwrap();
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .finish_context(
            request.window,
            request.id,
            Ok(Some("hierarchy-delete".into())),
        );
    settle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), before);
    context(&mut app, entity, &first);
    let request = app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .finish_context(request.window, request.id, Ok(None));
    settle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes.len(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_context_preserves_multi_selection_for_duplicate_and_delete() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = roots(&thread);
    let selection = vec![first.clone(), second.clone()];
    thread
        .handle()
        .command(move |session| session.select_nodes(&selection))
        .unwrap();
    settle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    context(&mut app, entity, &first);
    assert_eq!(thread.handle().read().snapshot.selected_node_ids.len(), 2);
    command(&mut app, entity, "hierarchy-duplicate");
    assert_eq!(
        thread.handle().read().snapshot.nodes.len(),
        before.len() + 2
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    let selection = vec![first.clone(), second];
    let selected_count = selection.len();
    thread
        .handle()
        .command(move |session| session.select_nodes(&selection))
        .unwrap();
    settle(&mut app);
    context(&mut app, entity, &first);
    command(&mut app, entity, "hierarchy-delete");
    assert_eq!(
        thread.handle().read().snapshot.nodes.len(),
        before.len() - selected_count
    );
    let undo = thread.handle().command(|session| session.undo()).unwrap();
    assert!(undo.is_success(), "{undo:?}");
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_inline_rename_commits_and_cancels_without_changing_node_identity() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = roots(&thread);
    settle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    context(&mut app, entity, &first);
    command(&mut app, entity, "hierarchy-rename");
    let input = source(&app, entity, &first, "hierarchy-rename-input");
    assert_eq!(
        app.world
            .resource::<acacia_ui::script::UiPresentationSnapshot>()
            .documents()[0]
            .focused
            .get(),
        Some(input.element)
    );
    type_field(&mut app, entity, &input, "Camera rig");
    submit_field(&mut app, entity, input);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == first)
            .unwrap()
            .name,
        "Camera rig"
    );
    context(&mut app, entity, &first);
    command(&mut app, entity, "hierarchy-rename");
    let input = source(&app, entity, &first, "hierarchy-rename-input");
    type_field(&mut app, entity, &input, "discarded");
    finish_field(&mut app, entity, input, acacia_ui_api::UiActionKind::Cancel);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == first)
            .unwrap()
            .name,
        "Camera rig"
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_mark_and_move_uses_history_and_discards_a_stale_context_action() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = roots(&thread);
    settle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    context(&mut app, entity, &first);
    command(&mut app, entity, "hierarchy-mark");
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .reparent_marked_node,
        first
    );
    context(&mut app, entity, &second);
    command(&mut app, entity, "hierarchy-reparent");
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == first)
            .unwrap()
            .parent_id
            .as_deref(),
        Some(second.as_str())
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    settle(&mut app);
    context(&mut app, entity, &first);
    thread
        .handle()
        .command(move |session| session.select_node(&second))
        .unwrap();
    command(&mut app, entity, "hierarchy-duplicate");
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_creation_submenu_uses_registered_node_declarations() {
    let (mut app, thread, entity) = service_fixture();
    let (parent, _) = roots(&thread);
    authoring::install_node(&mut app, &thread);
    let before = thread.handle().read().snapshot.nodes.clone();
    context(&mut app, entity, &parent);
    command(&mut app, entity, "hierarchy-create");
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let menu = document.element_handle("hierarchy-create-menu").unwrap();
        let preset = document
            .collection_item_handle(
                menu,
                &acacia_ui::UiSelectionKey::Text("node:test-node".into()),
                "menu-command",
            )
            .unwrap();
        center(&app, entity, preset)
    };
    click_at(&mut app, point);
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.nodes.len(), before.len() + 1);
    let child = snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .unwrap();
    assert_eq!(child.parent_id.as_deref(), Some(parent.as_str()));
    assert_eq!(child.name, "Test Node");
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A row fills while the pointer rests on its label, the way Slint fills a
/// hierarchy row while the TouchArea covering it is hovered: `:hover` holds on
/// the row the label sits in.
#[test]
fn a_hierarchy_row_fills_while_the_pointer_rests_on_its_label() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = roots(&thread);
    settle(&mut app);
    let row = source(&app, entity, &first, "hierarchy-row");
    let fill = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let color = document
            .style(document.resolve(row.element).unwrap())
            .background_color;
        [color.r, color.g, color.b, color.a]
    };
    let (label, height) = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = document
            .view()
            .children(document.resolve(row.element).unwrap())[0];
        let rect = acacia_ui::presentation_element_rect(&app.world, document, row.element);
        (
            acacia_ui::UiActionSource::new(document, node),
            rect.unwrap().height.get(),
        )
    };
    let on_label = center(&app, entity, label.element);

    pointer_frame(&mut app, on_label, false);
    settle(&mut app);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(
            document.hovered_node,
            Some(document.resolve(label.element).unwrap()),
            "the pointer rests on the label"
        );
    }
    let hover = 24.0 / 255.0;
    assert!(
        fill(&app)
            .iter()
            .zip([hover, hover, hover, 1.0])
            .all(|(channel, expected)| (channel - expected).abs() < 0.001),
        "{:?}",
        fill(&app)
    );

    // On the next row down, this one is bare again.
    pointer_frame(&mut app, [on_label[0], on_label[1] + height], false);
    settle(&mut app);
    assert_eq!(fill(&app)[3], 0.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
