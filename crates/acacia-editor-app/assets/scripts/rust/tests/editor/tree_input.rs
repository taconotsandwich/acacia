use super::*;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;

fn point(
    app: &App,
    entity: acacia_core::Entity,
    tree: &str,
    key: &str,
    disclosure: bool,
) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let local = match (tree, disclosure) {
        ("hierarchy", true) => "hierarchy-disclosure",
        ("hierarchy", false) => "hierarchy-row",
        _ => "structure-row",
    };
    let element = document
        .collection_item_handle(
            document.element_handle(tree).unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

fn key(app: &mut App, name: &str) {
    viewport::keys(app, &[(name, true), (name, false)]);
}

#[test]
fn preloaded_hierarchy_mounts_expanded_children_before_selection() {
    crate::initialize_editor_registry();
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

/// The chevron folds and unfolds its row without touching the selection, as
/// Slint's disclosure cell does; the rows take no arrow keys.
#[test]
fn hierarchy_disclosure_folds_without_changing_the_selection() {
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
    run_until_idle(&mut app);
    let collapsed = |thread: &SessionThread| {
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .hierarchy
            .collapsed
            .contains(&parent)
    };
    let row = point(&app, entity, "hierarchy", &parent, false);
    click_at(&mut app, row);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, parent);
    assert!(!collapsed(&thread));
    let child_row = point(&app, entity, "hierarchy", &child, false);
    click_at(&mut app, child_row);
    let disclosure = point(&app, entity, "hierarchy", &parent, true);
    click_at(&mut app, disclosure);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, child);
    assert!(collapsed(&thread));
    key(&mut app, "ArrowRight");
    assert!(collapsed(&thread));
    click_at(&mut app, disclosure);
    assert!(!collapsed(&thread));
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
    run_until_idle(&mut app);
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
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .rename
            .is_none()
    );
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
    run_until_idle(&mut app);
    let row = point(&app, entity, "hierarchy", &selected, false);
    click_at(&mut app, row);
    key(&mut app, "Escape");
    assert!(thread.handle().read().snapshot.selected_node_ids.is_empty());
    click_at(&mut app, row);
    let blank = menus::point(&app, entity, "hierarchy-blank", None);
    click_at(&mut app, blank);
    assert!(thread.handle().read().snapshot.selected_node_ids.is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's shortcut scope and Edit menu act on world nodes alone
/// (`shortcut_scope.slint:87-97`): a structure row takes no key, and the Edit
/// menu's node items stay off while only an asset element is selected.
#[test]
fn structure_rows_take_no_keys_and_the_edit_menu_keeps_to_world_nodes() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    let panel = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    let count = panel.rows.len();
    let target = panel
        .rows
        .iter()
        .rev()
        .find(|row| !row.id.is_empty())
        .unwrap()
        .id
        .clone();
    let row = point(&app, entity, "asset-structure", &target, false);
    click_at(&mut app, row);
    let selection = |thread: &SessionThread| {
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .structure_selection
            .element_id
            .clone()
    };
    assert_eq!(selection(&thread), target, "a click selects the element");
    for name in ["F2", "Delete", "Backspace", "Escape"] {
        key(&mut app, name);
    }
    let snapshot = thread.handle().read().snapshot;
    assert!(snapshot.presentation.rename.is_none(), "F2 renames nothing");
    assert_eq!(
        AssetStructurePanel::from_snapshot(&snapshot).rows.len(),
        count
    );
    assert_eq!(selection(&thread), target, "Escape keeps the selection");
    assert!(snapshot.selected_node_ids.is_empty());
    for id in ["rename", "duplicate", "delete"] {
        assert!(
            !super::menu_items::item(&app, id).unwrap().enabled,
            "Edit > {id} needs a world node"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
