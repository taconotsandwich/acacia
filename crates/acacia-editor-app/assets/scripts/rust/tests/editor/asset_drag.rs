use super::*;
use acacia_editor::{
    presentation::{
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
    },
    session::{EditorSession, InspectorFieldEdit},
};

fn point(app: &App, entity: acacia_core::Entity, view: &str, key: &str, local: &str) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document
        .collection_item_handle(
            document.element_handle(view).unwrap(),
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

fn carry(app: &mut App, start: [f32; 2], end: [f32; 2]) {
    pointer_frame(app, start, true);
    pointer_frame(app, [start[0] + 8.0, start[1]], true);
    pointer_frame(app, end, true);
    run_until_idle(app);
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
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("drag"), None).unwrap();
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
        run_until_idle(&mut app);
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
        run_until_idle(&mut app);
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
            run_until_idle(&mut app);
        }
        pointer_frame(&mut app, target, false);
        run_until_idle(&mut app);
        assert_eq!(
            thread.handle().read().snapshot.nodes.len(),
            before + 1,
            "{focus_lost_mid_drag}"
        );
        thread.handle().command(|session| session.undo()).unwrap();
        run_until_idle(&mut app);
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
    run_until_idle(&mut app);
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
        run_until_idle(&mut app);
        assert_eq!(thread.handle().read().snapshot.nodes, before);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Inspects a new node with a UI canvas and scrolls the canvas's asset field
/// into view. Returns the node's id and the field's row.
fn canvas_field(
    app: &mut App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
) -> (String, InspectorRow) {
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
    run_until_idle(app);
    let snapshot = thread.handle().read().snapshot;
    let panel =
        InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
    let (index, field) = panel
        .rows
        .into_iter()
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
        .resource_mut::<acacia_ui_script::UiPresentationCommands>()
        .set_scroll_offset(view, [0.0, index as f32 * 26.0]);
    run_until_idle(app);
    (node, field)
}

/// The row that edits what `field` edits, as the session shows it now.
fn current(thread: &SessionThread, field: &InspectorRow) -> InspectorRow {
    let snapshot = thread.handle().read().snapshot;
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
        .rows
        .into_iter()
        .find(|row| row.key == field.key)
        .unwrap()
}

#[test]
fn dragging_an_asset_into_a_reference_field_preserves_the_inspected_node() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let asset = thread.handle().read().snapshot.selected_asset_id.clone();
    let (node, field) = canvas_field(&mut app, &thread, entity);
    let before = thread.handle().read().snapshot;
    let source = point(
        &app,
        entity,
        "assets",
        &format!("asset:{asset}"),
        "asset-entry",
    );
    let target = point(&app, entity, "inspector-fields", &field.key, "field-picker");
    carry(&mut app, source, target);
    pointer_frame(&mut app, target, false);
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.inspector_target_id, node);
    assert_eq!(current(&thread, &field).raw_value, asset);
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before.nodes);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's field takes the drop with the stamp its row holds when the drag
/// ends, so a value that changes under the drag, as Play's does each tick,
/// does not turn the drop into a stale edit.
#[test]
fn an_asset_drop_applies_to_a_field_whose_value_changed_during_the_drag() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let asset = thread.handle().read().snapshot.selected_asset_id.clone();
    let (_, field) = canvas_field(&mut app, &thread, entity);
    let (stamp, value) = (field.stamp.clone(), asset.clone());
    let result = thread
        .handle()
        .command(move |session| {
            session.edit_inspector_field(&stamp, InspectorFieldEdit::Value(&value))
        })
        .unwrap();
    assert!(result.is_success(), "{result:?}");
    run_until_idle(&mut app);
    let source = point(
        &app,
        entity,
        "assets",
        &format!("asset:{asset}"),
        "asset-entry",
    );
    let target = point(&app, entity, "inspector-fields", &field.key, "field-picker");
    carry(&mut app, source, target);
    let stamp = current(&thread, &field).stamp;
    let result = thread
        .handle()
        .command(move |session| session.edit_inspector_field(&stamp, InspectorFieldEdit::Value("")))
        .unwrap();
    assert!(result.is_success(), "{result:?}");
    run_until_idle(&mut app);
    assert_eq!(current(&thread, &field).raw_value, "");
    pointer_frame(&mut app, target, false);
    run_until_idle(&mut app);
    assert_eq!(current(&thread, &field).raw_value, asset);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's tile drag lights the hierarchy row under it and nothing over the
/// viewport, leaves the selection alone, and drops while Play runs.
#[test]
fn an_asset_drag_selects_nothing_lights_rows_and_drops_during_play() {
    let (_temp, mut app, thread, entity, asset, parent) = node_asset_project();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.clear_selection().is_success());
            session
                .install_play_backend(super::transport::Backend::default())
                .unwrap();
            assert!(session.enter_play_mode().unwrap().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot;
    assert!(before.play_session_state.is_active());
    assert_ne!(before.selected_asset_id, asset);
    let source = point(
        &app,
        entity,
        "assets",
        &format!("asset:{asset}"),
        "asset-entry",
    );
    let viewport = menus::point(&app, entity, "world-input", None);
    carry(&mut app, source, viewport);
    let world = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let input = document.element_handle("world-input").unwrap();
        document
            .view()
            .classes(document.resolve(input).unwrap())
            .to_vec()
    };
    assert!(!world.iter().any(|class| class == "asset-drop-hover"));
    let row = point(&app, entity, "hierarchy", &parent, "hierarchy-row");
    pointer_frame(&mut app, row, true);
    run_until_idle(&mut app);
    assert!(super::tree_drag::lit_in(
        &app,
        entity,
        "hierarchy",
        "hierarchy-row",
        &parent
    ));
    assert_ne!(thread.handle().read().snapshot.selected_asset_id, asset);
    pointer_frame(&mut app, row, false);
    run_until_idle(&mut app);
    let after = thread.handle().read().snapshot;
    assert_eq!(after.nodes.len(), before.nodes.len() + 1);
    assert_ne!(after.selected_asset_id, asset);
    assert!(!super::tree_drag::lit_in(
        &app,
        entity,
        "hierarchy",
        "hierarchy-row",
        &parent
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A drop the world refuses logs Slint's warning, from the "world" source.
#[test]
fn a_refused_asset_drop_logs_a_world_warning() {
    // The viewport places a drop through the render services.
    let temp = tempfile::tempdir().unwrap();
    let session = asset_preview::project_session(&temp.path().join("preview"));
    let (mut app, thread, entity) = service_fixture_with(session);
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot.selected_asset_id.clone();
    let node = snapshot.nodes[0].id.clone();
    for target in ["hierarchy", "viewport"] {
        let source = point(
            &app,
            entity,
            "assets",
            &format!("asset:{asset}"),
            "asset-entry",
        );
        let end = if target == "hierarchy" {
            point(&app, entity, "hierarchy", &node, "hierarchy-row")
        } else {
            menus::point(&app, entity, "world-input", None)
        };
        carry(&mut app, source, end);
        pointer_frame(&mut app, end, false);
        run_until_idle(&mut app);
        let after = thread.handle().read().snapshot;
        let entry = after.console_entries.last().cloned().unwrap();
        assert_eq!(entry.level, acacia_editor::state::ConsoleLevel::Warn);
        assert_eq!(
            entry.message,
            format!("Only node or model assets can be dropped into the {target}.")
        );
        assert_eq!(entry.source, "world");
        assert_eq!(after.nodes, snapshot.nodes);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
