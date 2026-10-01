use super::*;
use acacia_editor::{
    presentation::{asset_structure::AssetStructurePanel, inspector::InspectorPanel},
    session::EditorSession,
};

fn point(app: &App, entity: acacia_core::Entity, view: &str, key: &str, local: &str) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document
        .collection_item_handle(
            document.element_handle(view).unwrap(),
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

fn carry(app: &mut App, start: [f32; 2], end: [f32; 2]) {
    pointer_frame(app, start, true);
    pointer_frame(app, [start[0] + 8.0, start[1]], true);
    pointer_frame(app, end, true);
    settle(app);
}

/// A project whose asset browser shows one node asset. Returns the app with
/// the asset's id and the id of the world's root node.
fn node_asset_project() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    String,
    String,
) {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(&temp.path().join("drag"), None).unwrap();
    assert!(session.create_node().is_success());
    let node = session.snapshot().selected_node_id;
    let (result, path) = session.create_node_asset(&node, "DropNode");
    assert!(result.is_success(), "{result:?}");
    let path = path.unwrap();
    let snapshot = session.snapshot();
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let parent = snapshot
        .nodes
        .iter()
        .find(|node| node.parent_id.is_none())
        .unwrap()
        .id
        .clone();
    assert!(session.set_asset_browser_folder("node-assets").is_success());
    let (app, thread, entity) = service_fixture_with(session);
    (temp, app, thread, entity, asset, parent)
}

#[test]
fn node_asset_drags_use_hierarchy_and_viewport_commands_with_single_step_undo() {
    let (_temp, mut app, thread, entity, asset, parent) = node_asset_project();
    for viewport in [false, true] {
        let before = thread.handle().read().snapshot;
        let source = point(
            &app,
            entity,
            "assets",
            &format!("asset:{asset}"),
            "asset-entry",
        );
        let target = if viewport {
            menus::point(&app, entity, "world-input", None)
        } else {
            point(&app, entity, "hierarchy", &parent, "hierarchy-row")
        };
        carry(&mut app, source, target);
        assert_eq!(thread.handle().read().snapshot.nodes, before.nodes);
        pointer_frame(&mut app, target, false);
        settle(&mut app);
        let after = thread.handle().read().snapshot;
        assert_eq!(after.nodes.len(), before.nodes.len() + 1);
        let node = after
            .nodes
            .iter()
            .find(|node| node.id == after.selected_node_id)
            .unwrap();
        if !viewport {
            assert_eq!(node.parent_id.as_deref(), Some(parent.as_str()));
        }
        assert_eq!(after.assets, before.assets);
        thread.handle().command(|session| session.undo()).unwrap();
        settle(&mut app);
        assert_eq!(thread.handle().read().snapshot.nodes, before.nodes);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn asset_drags_outlive_their_window_focus() {
    let (_temp, mut app, thread, entity, asset, parent) = node_asset_project();
    // Slint keeps a press its window never had focus for, or loses focus
    // during: either drag drops the asset once the release arrives.
    for focus_lost_mid_drag in [false, true] {
        window_focus(&mut app, focus_lost_mid_drag);
        let before = thread.handle().read().snapshot.nodes.len();
        let source = point(
            &app,
            entity,
            "assets",
            &format!("asset:{asset}"),
            "asset-entry",
        );
        let target = point(&app, entity, "hierarchy", &parent, "hierarchy-row");
        carry(&mut app, source, target);
        if focus_lost_mid_drag {
            window_focus(&mut app, false);
            settle(&mut app);
        }
        pointer_frame(&mut app, target, false);
        settle(&mut app);
        assert_eq!(
            thread.handle().read().snapshot.nodes.len(),
            before + 1,
            "{focus_lost_mid_drag}"
        );
        thread.handle().command(|session| session.undo()).unwrap();
        settle(&mut app);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn cancelled_and_stale_asset_drags_do_not_create_nodes() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let asset = thread
        .handle()
        .with_session(|session| {
            let node = session.snapshot().nodes[0].id.clone();
            let (result, path) = session.create_node_asset(&node, "Dropped");
            assert!(result.is_success(), "{result:?}");
            let id = session
                .snapshot()
                .assets
                .iter()
                .find(|asset| Some(&asset.path) == path.as_ref())
                .unwrap()
                .id
                .clone();
            session.set_asset_browser_folder("node-assets");
            id
        })
        .unwrap();
    settle(&mut app);
    for replace_world in [false, true] {
        let source = point(
            &app,
            entity,
            "assets",
            &format!("asset:{asset}"),
            "asset-entry",
        );
        let target = menus::point(&app, entity, "hierarchy", None);
        carry(&mut app, source, target);
        if replace_world {
            thread
                .handle()
                .command(|session| session.new_world(None))
                .unwrap();
        } else {
            viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
        }
        let before = thread.handle().read().snapshot.nodes.clone();
        pointer_frame(&mut app, target, false);
        settle(&mut app);
        assert_eq!(thread.handle().read().snapshot.nodes, before);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn dragging_an_asset_into_a_reference_field_preserves_the_inspected_node() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let asset = thread.handle().read().snapshot.selected_asset_id.clone();
    let node = thread
        .handle()
        .with_session(|session| {
            assert!(session.create_node().is_success());
            let node = session.snapshot().selected_node_id;
            let result = session.attach_component_to_node(&node, "UICanvas");
            assert!(result.is_success(), "{result:?}");
            node
        })
        .unwrap();
    settle(&mut app);
    let before = thread.handle().read().snapshot;
    let panel =
        InspectorPanel::from_snapshot(&before, &AssetStructurePanel::from_snapshot(&before));
    let (index, field) = panel
        .rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.editor_kind == "asset" && row.component == "UICanvas")
        .unwrap();
    let view = app
        .world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle("inspector-fields")
        .unwrap();
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .set_scroll_offset(view, [0.0, index as f32 * 26.0]);
    settle(&mut app);
    let source = point(
        &app,
        entity,
        "assets",
        &format!("asset:{asset}"),
        "asset-entry",
    );
    let target = point(
        &app,
        entity,
        "inspector-fields",
        &field.stamp,
        "field-picker",
    );
    carry(&mut app, source, target);
    pointer_frame(&mut app, target, false);
    settle(&mut app);
    let after = thread.handle().read().snapshot;
    assert_eq!(after.inspector_target_id, node);
    let panel = InspectorPanel::from_snapshot(&after, &AssetStructurePanel::from_snapshot(&after));
    let current = panel
        .rows
        .iter()
        .find(|row| row.component == field.component && row.field_key == field.field_key)
        .unwrap();
    assert_eq!(current.raw_value, asset);
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before.nodes);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
