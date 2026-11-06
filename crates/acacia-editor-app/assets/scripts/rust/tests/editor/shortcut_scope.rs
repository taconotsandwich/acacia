use super::*;
use acacia_window::WindowId;

fn key(app: &mut App, name: &str) {
    viewport::keys(app, &[(name, true), (name, false)]);
}

/// A world with one node, which the session selects as it creates it.
fn world_with_node(app: &mut App, thread: &SessionThread) -> String {
    let node = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            session.snapshot().selected_node_id
        })
        .unwrap();
    run_until_idle(app);
    node
}

pub(super) fn node_count(thread: &SessionThread) -> usize {
    thread.handle().read().snapshot.nodes.len()
}

pub(super) fn renaming(thread: &SessionThread) -> Option<String> {
    thread
        .handle()
        .read()
        .snapshot
        .presentation
        .rename
        .as_ref()
        .map(|rename| rename.target.clone())
}

/// Slint's shortcut scope deletes the world selection on Delete or Backspace,
/// Shift allowed, wherever focus is in the window (`shortcut_scope.slint`).
#[test]
fn delete_and_backspace_delete_the_world_selection_anywhere_in_the_window() {
    let (mut app, thread, _entity) = fixture();
    let node = world_with_node(&mut app, &thread);
    let before = node_count(&thread);
    key(&mut app, "Delete");
    assert_eq!(node_count(&thread), before - 1, "no row needs focus");
    thread.handle().command(|session| session.undo()).unwrap();
    assert!(
        thread
            .handle()
            .with_session(move |session| session.select_node(&node))
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut app);
    viewport::keys(
        &mut app,
        &[
            ("ShiftLeft", true),
            ("Backspace", true),
            ("Backspace", false),
            ("ShiftLeft", false),
        ],
    );
    assert_eq!(node_count(&thread), before - 1, "Shift still deletes");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Edit > Rename declares F2, and the editor fires every declared shortcut.
#[test]
fn f2_renames_the_selected_node_without_row_focus() {
    let (mut app, thread, _entity) = fixture();
    let node = world_with_node(&mut app, &thread);
    key(&mut app, "F2");
    assert_eq!(renaming(&thread), Some(node));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A focused text field keeps these keys, and an open menu takes Delete and
/// Escape before the scope does: Escape closes the menu and leaves the
/// selection. Menu shortcuts such as F2 still run first (`process_key_input`).
#[test]
fn text_fields_and_open_menus_keep_the_scope_keys() {
    let (mut app, thread, entity) = fixture();
    let node = world_with_node(&mut app, &thread);
    let before = node_count(&thread);
    let filter = menus::point(&app, entity, "hierarchy-filter", None);
    click_at(&mut app, filter);
    key(&mut app, "Delete");
    key(&mut app, "F2");
    key(&mut app, "Escape");
    assert_eq!(node_count(&thread), before);
    assert_eq!(renaming(&thread), None);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, node);
    // Tab moves focus from the filter on to the World View, which takes no
    // text.
    key(&mut app, "Tab");
    menus::open(&mut app, entity, "menu-edit");
    key(&mut app, "Delete");
    assert_eq!(node_count(&thread), before);
    key(&mut app, "Escape");
    assert_eq!(thread.handle().read().snapshot.selected_node_id, node);
    key(&mut app, "Escape");
    assert!(thread.handle().read().snapshot.selected_node_ids.is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A floating Hierarchy window is part of the editor's scope too.
#[test]
fn escape_clears_the_selection_in_a_floating_hierarchy_window() {
    use acacia_editor::dock::controller::DockWindow;
    use acacia_editor_ui::dock::EditorDock;

    let (mut app, thread, entity) = fixture();
    world_with_node(&mut app, &thread);
    let window = WindowId(7);
    app.world.resource_mut::<Windows>().states.insert(
        window,
        WindowState {
            id: window,
            width: 520,
            height: 620,
            ..Default::default()
        },
    );
    app.world
        .get_component_mut::<UICanvas>(entity)
        .unwrap()
        .target_window = window;
    let mut frame = app
        .world
        .resource_mut::<EditorDock>()
        .frames
        .remove(&0)
        .unwrap();
    frame.owner = DockWindow::Floating("world-hierarchy".into());
    frame.leaves.retain(|leaf| {
        leaf.tabs
            .iter()
            .any(|tab| tab.panel_id == "world-hierarchy")
    });
    frame.leaves[0]
        .tabs
        .retain(|tab| tab.panel_id == "world-hierarchy");
    frame.leaves[0].selected_panel = "world-hierarchy".into();
    frame.splitters.clear();
    app.world
        .resource_mut::<EditorDock>()
        .frames
        .insert(window.0, frame);
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    viewport::keys_in(&mut app, window, &[("Escape", true), ("Escape", false)]);
    assert!(thread.handle().read().snapshot.selected_node_ids.is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
