use super::*;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;

fn point(app: &App, entity: acacia_core::Entity, tree: &str, key: &str, gutter: bool) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let row = document
        .collection_item_handle(
            document.element_handle(tree).unwrap(),
            &acacia_ui::UiSelectionKey::Text(key.into()),
            if tree == "hierarchy" {
                "hierarchy-row"
            } else {
                "structure-row"
            },
        )
        .unwrap();
    let rect = acacia_ui::presentation_element_rect(&app.world, document, row).unwrap();
    [
        rect.x + if gutter { 8.0 } else { rect.width.get() / 2.0 },
        rect.y + rect.height.get() / 2.0,
    ]
}

fn key(app: &mut App, name: &str) {
    viewport::keys(app, &[(name, true), (name, false)]);
}

#[test]
fn preloaded_hierarchy_mounts_expanded_children_before_selection() {
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        assert!(session.create_node().is_success());
        session.clear_selection();
        session
    })
    .unwrap();
    let child = thread
        .handle()
        .read()
        .snapshot
        .nodes
        .iter()
        .find(|node| node.parent_id.is_some())
        .unwrap()
        .id
        .clone();
    let (mut app, thread, entity) = fixture_from(thread);
    let child_row = point(&app, entity, "hierarchy", &child, false);
    click_at(&mut app, child_row);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, child);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_row_selection_folding_and_arrow_navigation_are_independent() {
    let (mut app, thread, entity) = fixture();
    let (parent, child) = thread
        .handle()
        .with_session(|session| {
            session.new_world(None);
            session.create_node();
            let parent = session.snapshot().selected_node_id;
            session.create_node();
            (parent, session.snapshot().selected_node_id)
        })
        .unwrap();
    settle(&mut app);
    let row = point(&app, entity, "hierarchy", &parent, false);
    click_at(&mut app, row);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, parent);
    assert!(!thread
        .handle()
        .read()
        .snapshot
        .presentation
        .hierarchy
        .collapsed
        .contains(&parent));
    let child_row = point(&app, entity, "hierarchy", &child, false);
    click_at(&mut app, child_row);
    let disclosure = point(&app, entity, "hierarchy", &parent, true);
    click_at(&mut app, disclosure);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, child);
    assert!(thread
        .handle()
        .read()
        .snapshot
        .presentation
        .hierarchy
        .collapsed
        .contains(&parent));
    key(&mut app, "ArrowRight");
    assert!(!thread
        .handle()
        .read()
        .snapshot
        .presentation
        .hierarchy
        .collapsed
        .contains(&parent));
    key(&mut app, "ArrowRight");
    assert_eq!(thread.handle().read().snapshot.selected_node_id, child);
    key(&mut app, "ArrowLeft");
    assert_eq!(thread.handle().read().snapshot.selected_node_id, parent);
    key(&mut app, "End");
    assert_eq!(thread.handle().read().snapshot.selected_node_id, child);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hierarchy_rename_delete_and_clear_respect_text_focus_and_modals() {
    let (mut app, thread, entity) = fixture();
    let selected = thread
        .handle()
        .with_session(|session| {
            session.new_world(None);
            session.create_node();
            session.snapshot().selected_node_id
        })
        .unwrap();
    settle(&mut app);
    let row = point(&app, entity, "hierarchy", &selected, false);
    click_at(&mut app, row);
    key(&mut app, "F2");
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .rename
            .as_ref()
            .unwrap()
            .target,
        selected
    );
    let before = thread.handle().read().snapshot.nodes.len();
    key(&mut app, "Delete");
    assert_eq!(thread.handle().read().snapshot.nodes.len(), before);
    key(&mut app, "Escape");
    assert!(thread
        .handle()
        .read()
        .snapshot
        .presentation
        .rename
        .is_none());
    assert_eq!(thread.handle().read().snapshot.selected_node_id, selected);
    click_at(&mut app, row);
    app.world
        .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
        .dialog_open = true;
    key(&mut app, "Delete");
    assert_eq!(thread.handle().read().snapshot.nodes.len(), before);
    app.world
        .resource_mut::<acacia_editor_ui::platform::EditorPlatform>()
        .dialog_open = false;
    key(&mut app, "Delete");
    assert_eq!(thread.handle().read().snapshot.nodes.len(), before - 1);
    thread.handle().command(|session| session.undo()).unwrap();
    settle(&mut app);
    let row = point(&app, entity, "hierarchy", &selected, false);
    click_at(&mut app, row);
    key(&mut app, "Escape");
    assert!(thread.handle().read().snapshot.selected_node_ids.is_empty());
    click_at(&mut app, row);
    let blank = menus::point(&app, entity, "hierarchy", None);
    click_at(&mut app, blank);
    assert!(thread.handle().read().snapshot.selected_node_ids.is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn structure_edit_menu_keeps_its_target_and_keyboard_edits_use_document_history() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    let panel = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    let selected = panel.selected_id;
    let count = panel.rows.len();
    let row = point(&app, entity, "asset-structure", &selected, false);
    click_at(&mut app, row);
    key(&mut app, "F2");
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .rename
            .as_ref()
            .unwrap()
            .target,
        selected
    );
    key(&mut app, "Escape");
    click_at(&mut app, row);
    let menu = menus::point(&app, entity, "menu-edit-open", None);
    click_at(&mut app, menu);
    let duplicate = menus::point(&app, entity, "menu-edit", Some("duplicate"));
    click_at(&mut app, duplicate);
    let panel = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    assert_eq!(panel.rows.len(), count + 1);
    assert_ne!(panel.selected_id, selected);
    let row = point(&app, entity, "asset-structure", &panel.selected_id, false);
    click_at(&mut app, row);
    key(&mut app, "Backspace");
    assert_eq!(
        AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot)
            .rows
            .len(),
        count
    );
    thread.handle().command(|session| session.undo()).unwrap();
    thread.handle().command(|session| session.undo()).unwrap();
    settle(&mut app);
    assert_eq!(
        AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot)
            .rows
            .len(),
        count
    );
    let row = point(&app, entity, "asset-structure", &selected, false);
    click_at(&mut app, row);
    key(&mut app, "Escape");
    assert!(thread
        .handle()
        .read()
        .snapshot
        .presentation
        .structure_selection
        .element_id
        .is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
