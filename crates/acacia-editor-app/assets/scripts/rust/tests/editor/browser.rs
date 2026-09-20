use super::*;

#[test]
fn populated_hierarchy_mounts_records_and_selects_nodes_through_pointer_input() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .command(|session| session.new_world(None))
        .unwrap();
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    let first = thread.handle().read().snapshot.selected_node_id.clone();
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    assert_ne!(thread.handle().read().snapshot.selected_node_id, first);
    settle(&mut app);
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let view = document.element_handle("hierarchy").unwrap();
        let row = document
            .collection_item_handle(
                view,
                &acacia_ui::UiSelectionKey::Text(first.clone()),
                "hierarchy-row",
            )
            .expect("created nodes must be present in the authored hierarchy");
        let rect = acacia_ui::presentation_element_rect(&app.world, document, row).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    click_at(&mut app, point);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, first);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
