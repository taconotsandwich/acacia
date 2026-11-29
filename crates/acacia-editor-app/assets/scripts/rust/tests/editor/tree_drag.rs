use super::*;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;
use acacia_ui_editor::session::UiEditing;

fn point(app: &App, entity: acacia_core::Entity, tree: &str, key: &str, local: &str) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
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

/// Start a world holding two root nodes, returning their ids.
fn two_roots(thread: &SessionThread) -> (String, String) {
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

fn parent_of(thread: &SessionThread, id: &str) -> Option<String> {
    thread
        .handle()
        .read()
        .snapshot
        .nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .parent_id
        .clone()
}

/// Whether the hierarchy lights row `key` as the drop target.
fn lit(app: &App, entity: acacia_core::Entity, key: &str) -> bool {
    lit_in(app, entity, "hierarchy", "hierarchy-row", key)
}

/// Whether `tree` fills row `key` white, as the row a drag drops into.
pub(super) fn lit_in(
    app: &App,
    entity: acacia_core::Entity,
    tree: &str,
    local: &str,
    key: &str,
) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let row = document
        .collection_item_handle(
            document.element_handle(tree).unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap();
    document
        .style(document.resolve(row).unwrap())
        .background_color
        .r
        > 0.5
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
    run_until_idle(&mut app);
    // Slint fills the row a drag drops into with the accent.
    assert!(lit_in(
        &app,
        entity,
        "asset-structure",
        "structure-row",
        &target
    ));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert!(!lit_in(
        &app,
        entity,
        "asset-structure",
        "structure-row",
        &target
    ));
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
    run_until_idle(&mut app);
    let start = point(&app, entity, "asset-structure", &source, "structure-row");
    let end = point(&app, entity, "asset-structure", &target, "structure-row");
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert!(!lit_in(
        &app,
        entity,
        "asset-structure",
        "structure-row",
        &target
    ));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    // A press in a window without focus still drags the structure, as it
    // does the world hierarchy.
    window_focus(&mut app, false);
    run_until_idle(&mut app);
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    run_until_idle(&mut app);
    assert!(lit_in(
        &app,
        entity,
        "asset-structure",
        "structure-row",
        &target
    ));
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert_ne!(std::fs::read_to_string(&file).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn world_hierarchy_drag_uses_the_same_gesture_and_undoable_move() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = two_roots(&thread);
    run_until_idle(&mut app);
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
    run_until_idle(&mut app);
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
    run_until_idle(&mut app);
    let start = point(&app, entity, "hierarchy", &first, "hierarchy-row");
    let end = point(&app, entity, "hierarchy", &second, "hierarchy-row");
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    run_until_idle(&mut app);
    assert!(lit(&app, entity, &second));
    // Slint keeps the press when its window loses focus, and the platform
    // still reports the release to this window.
    window_focus(&mut app, false);
    run_until_idle(&mut app);
    assert!(lit(&app, entity, &second));
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert_eq!(parent_of(&thread, &first).as_deref(), Some(second.as_str()));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_hierarchy_drag_starts_in_a_window_without_focus() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = two_roots(&thread);
    // Another window holds focus, and Slint still takes this press as a drag.
    window_focus(&mut app, false);
    run_until_idle(&mut app);
    let start = point(&app, entity, "hierarchy", &first, "hierarchy-row");
    let end = point(&app, entity, "hierarchy", &second, "hierarchy-row");
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    run_until_idle(&mut app);
    assert!(lit(&app, entity, &second));
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert_eq!(parent_of(&thread, &first).as_deref(), Some(second.as_str()));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_hierarchy_drag_reparents_while_play_runs() {
    let (mut app, thread, entity) = fixture();
    let (first, second) = two_roots(&thread);
    thread
        .handle()
        .with_session(|session| {
            session
                .install_play_backend(super::transport::Backend::default())
                .unwrap();
            assert!(session.enter_play_mode().unwrap().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .play_session_state
            .is_active()
    );
    // Slint's hierarchy has no Play gate: the row drops as it does in edit.
    let start = point(&app, entity, "hierarchy", &first, "hierarchy-row");
    let end = point(&app, entity, "hierarchy", &second, "hierarchy-row");
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    assert_eq!(parent_of(&thread, &first).as_deref(), Some(second.as_str()));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// An element without an id cannot move. Slint still drags its row and lights
/// a drop on one, then logs "UI element '' does not exist"
/// (`asset_structure.slint:274, 283` pass the empty `row.id`); here such a row
/// neither drags nor takes a drop.
#[test]
fn rows_without_ids_neither_drag_nor_take_a_drop() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let source = std::path::Path::new(&snapshot.project_path).join(&asset.path);
    let markup = "<html><body><div><label>Loose</label></div><div data-acacia-id=\"kept\"><label data-acacia-id=\"moved\">Moved</label></div></body></html>";
    std::fs::write(&source, markup).unwrap();
    thread.handle().with_session(|_| ()).unwrap();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    for (from, onto) in [("unidentified:1", "kept"), ("moved", "unidentified:0")] {
        let start = point(&app, entity, "asset-structure", from, "structure-row");
        let end = point(&app, entity, "asset-structure", onto, "structure-row");
        pointer_frame(&mut app, start, true);
        pointer_frame(&mut app, end, true);
        run_until_idle(&mut app);
        let lit = lit_in(&app, entity, "asset-structure", "structure-row", onto);
        assert!(!lit, "{from} lights {onto}");
        pointer_frame(&mut app, end, false);
        run_until_idle(&mut app);
        assert_eq!(std::fs::read_to_string(&source).unwrap(), markup);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
