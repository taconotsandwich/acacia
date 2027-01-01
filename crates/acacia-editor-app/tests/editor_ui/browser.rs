use super::*;

#[test]
fn filtering_hierarchy_keeps_hidden_selection_and_restores_its_highlight() {
    let (mut app, thread, entity) = fixture();
    thread.handle().command(|session| session.new_world(None)).unwrap();
    thread.handle().command(|session| session.create_node()).unwrap();
    run_until_idle(&mut app);
    let selected = thread.handle().read().snapshot.selected_node_id.clone();
    let source = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle(&app.world, "hierarchy-filter").unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, field).unwrap())
    };
    type_field(&mut app, entity, &source, "no matching nodes");
    assert_eq!(thread.handle().read().snapshot.selected_node_id, selected);
    type_field(&mut app, entity, &source, "");
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let row = document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, "hierarchy").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(selected),
            "hierarchy-row",
        )
        .unwrap();
    let color = document
        .style(&app.world, document.resolve(&app.world, row).unwrap())
        .background_color;
    let fill = [color.r(), color.g(), color.b(), color.a()];
    let selection = acacia_editor_theme::SELECTION_BG;
    let expected = [
        f32::from(selection.red) / 255.0,
        f32::from(selection.green) / 255.0,
        f32::from(selection.blue) / 255.0,
        1.0,
    ];
    assert!(
        fill.iter()
            .zip(expected)
            .all(|(channel, expected)| (channel - expected).abs() < 0.002),
        "{fill:?}"
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn populated_hierarchy_mounts_records_and_selects_nodes_through_pointer_input() {
    let (mut app, thread, entity) = fixture();
    thread.handle().command(|session| session.new_world(None)).unwrap();
    thread.handle().command(|session| session.create_node()).unwrap();
    let first = thread.handle().read().snapshot.selected_node_id.clone();
    thread.handle().command(|session| session.create_node()).unwrap();
    assert_ne!(thread.handle().read().snapshot.selected_node_id, first);
    run_until_idle(&mut app);
    let point = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let view = document.element_handle(&app.world, "hierarchy").unwrap();
        let row = document
            .collection_item_handle(
                &app.world,
                view,
                &acacia_ui_mount::UISelectionKey::Text(first.clone()),
                "hierarchy-row",
            )
            .expect("created nodes must be present in the authored hierarchy");
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, row).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    click_at(&mut app, point);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, first);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
