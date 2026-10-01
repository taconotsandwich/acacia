use super::*;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;

fn point(app: &App, entity: acacia_core::Entity, tree: &str, key: &str, local: &str) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document
        .collection_item_handle(
            document.element_handle(tree).unwrap(),
            &acacia_ui::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap();
    let rect = acacia_ui::presentation_element_rect(&app.world, document, element).unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

fn cue(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui::presentation_visible(document, document.element_handle("tree-drop").unwrap())
        .unwrap()
}

#[test]
fn outline_drag_reparents_once_and_escape_cancels_the_next_drag() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let before = thread.handle().read().snapshot;
    let source = AssetStructurePanel::from_snapshot(&before).selected_id;
    let asset = before.selected_asset_id.clone();
    thread
        .handle()
        .command(move |session| session.insert_ui_document_template(&asset, "", "panel").0)
        .unwrap();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    let snapshot = thread.handle().read().snapshot;
    let panel = AssetStructurePanel::from_snapshot(&snapshot);
    let target = panel.selected_id.clone();
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == panel.asset_id)
        .unwrap();
    let file = std::path::Path::new(&snapshot.project_path).join(&asset.path);
    let before = std::fs::read_to_string(&file).unwrap();
    let start = point(&app, entity, "asset-structure", &source, "structure-row");
    let end = point(&app, entity, "asset-structure", &target, "structure-row");
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    settle(&mut app);
    assert!(cue(&app, entity));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    pointer_frame(&mut app, end, false);
    settle(&mut app);
    assert!(!cue(&app, entity));
    let after = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    let source_depth = after
        .rows
        .iter()
        .find(|row| row.id == source)
        .unwrap()
        .depth;
    let target_depth = after
        .rows
        .iter()
        .find(|row| row.id == target)
        .unwrap()
        .depth;
    assert_eq!(source_depth, target_depth + 1);
    assert_ne!(std::fs::read_to_string(&file).unwrap(), before);
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    settle(&mut app);
    let start = point(&app, entity, "asset-structure", &source, "structure-row");
    let end = point(&app, entity, "asset-structure", &target, "structure-row");
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    pointer_frame(&mut app, end, false);
    settle(&mut app);
    assert!(!cue(&app, entity));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn world_hierarchy_drag_uses_the_same_gesture_and_undoable_move() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let first = session.snapshot().selected_node_id;
            session.clear_selection();
            assert!(session.create_node().is_success());
            (first, session.snapshot().selected_node_id)
        })
        .unwrap();
    settle(&mut app);
    let before = thread
        .handle()
        .read()
        .snapshot
        .nodes
        .iter()
        .find(|node| node.id == first)
        .unwrap()
        .parent_id
        .clone();
    let start = point(&app, entity, "hierarchy", &first, "hierarchy-row");
    let end = point(&app, entity, "hierarchy", &second, "hierarchy-row");
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    pointer_frame(&mut app, end, false);
    settle(&mut app);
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
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == first)
            .unwrap()
            .parent_id,
        before
    );
    settle(&mut app);
    let start = point(&app, entity, "hierarchy", &first, "hierarchy-row");
    let end = point(&app, entity, "hierarchy", &second, "hierarchy-row");
    let lit = |app: &App| {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let row = document
            .collection_item_handle(
                document.element_handle("hierarchy").unwrap(),
                &acacia_ui::UiSelectionKey::Text(second.clone()),
                "hierarchy-row",
            )
            .unwrap();
        document
            .style(document.resolve(row).unwrap())
            .background_color
            .r
            > 0.5
    };
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    settle(&mut app);
    assert!(lit(&app));
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Focused(false),
        });
    settle(&mut app);
    assert!(!lit(&app));
    pointer_frame(&mut app, end, false);
    settle(&mut app);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .nodes
            .iter()
            .find(|node| node.id == first)
            .unwrap()
            .parent_id,
        before
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
