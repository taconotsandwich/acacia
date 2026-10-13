//! Where a press leaves keyboard focus. Slint's dock tabs, split handles,
//! hierarchy rows, log rows, timeline playhead, asset preview and asset
//! tiles take a press in a touch area of their own, so the press reaches no
//! focus scope: focus stays where it was.

use super::*;
use acacia_ui_api::UiElementId;

fn focused(app: &App) -> Option<UiElementId> {
    app.world
        .resource::<acacia_ui::script::UiPresentationSnapshot>()
        .documents()[0]
        .focused
        .get()
}

fn item(app: &App, entity: acacia_core::Entity, list: &str, key: &str, local: &str) -> UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            document.element_handle(list).unwrap(),
            &acacia_ui::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap()
}

/// Click the hierarchy filter, which takes focus, as a person does before
/// pressing somewhere else.
fn focus_the_filter(app: &mut App, entity: acacia_core::Entity) -> UiElementId {
    click_at(app, menus::point(app, entity, "hierarchy-filter", None));
    let filter = {
        let store = app.world.resource::<UiDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle("hierarchy-filter")
            .unwrap()
    };
    assert_eq!(focused(app), Some(filter), "a click focuses the filter");
    filter
}

#[test]
fn a_press_on_a_dock_tab_a_split_handle_or_a_hierarchy_row_leaves_focus_where_it_was() {
    let (mut app, thread, entity) = fixture();
    let (first, _) = hierarchy::roots(&thread);
    settle(&mut app);
    let filter = focus_the_filter(&mut app, entity);

    let tab = item(&app, entity, "dock-tabs", "log", "dock-tab");
    let at = hierarchy::center(&app, entity, tab);
    click_at(&mut app, at);
    assert_eq!(focused(&app), Some(filter), "a dock tab takes no focus");

    let handle = item(&app, entity, "dock-splitters", "0", "dock-splitter");
    let at = hierarchy::center(&app, entity, handle);
    click_at(&mut app, at);
    assert_eq!(focused(&app), Some(filter), "a split handle takes no focus");

    let row = item(&app, entity, "hierarchy", &first, "hierarchy-row");
    let at = hierarchy::center(&app, entity, row);
    click_at(&mut app, at);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, first);
    assert_eq!(
        focused(&app),
        Some(filter),
        "a hierarchy row takes no focus"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's log row is a touch area too: a press selects the entry and the
/// command field keeps the keyboard.
#[test]
fn a_press_on_a_log_row_selects_it_and_leaves_the_command_field_focused() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            session.push_console_entry(acacia_editor::state::ConsoleEntry::info("First", "test"));
            session.push_console_entry(acacia_editor::state::ConsoleEntry::info("Second", "test"));
        })
        .unwrap();
    activity::show(&mut app, "log");
    settle(&mut app);
    let field = {
        let store = app.world.resource::<UiDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle("console-command")
            .unwrap()
    };
    assert_eq!(
        focused(&app),
        Some(field),
        "showing the log focuses its field"
    );
    let row = item(&app, entity, "logs", "0", "log-row");
    let at = hierarchy::center(&app, entity, row);
    click_at(&mut app, at);
    let summary = thread
        .handle()
        .read()
        .snapshot
        .log_panel
        .selected
        .as_ref()
        .map(|row| row.summary.clone());
    assert_eq!(summary.as_deref(), Some("First"));
    assert_eq!(focused(&app), Some(field), "a log row takes no focus");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_press_on_the_timeline_playhead_leaves_focus_where_it_was() {
    let (_temp, mut app, thread, entity, _) = timeline::project_fixture();
    let filter = focus_the_filter(&mut app, entity);
    let at = menus::point(&app, entity, "timeline-scrub", None);
    click_at(&mut app, at);
    assert_eq!(focused(&app), Some(filter));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_press_on_the_asset_preview_leaves_focus_where_it_was() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    asset_preview::show(&mut app, "viewport", "asset-preview");
    let filter = focus_the_filter(&mut app, entity);
    let at = menus::point(&app, entity, "asset-preview-input", None);
    click_at(&mut app, at);
    assert_eq!(focused(&app), Some(filter));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_press_on_an_asset_tile_leaves_focus_where_it_was() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let filter = focus_the_filter(&mut app, entity);
    let asset = thread.handle().read().snapshot.selected_asset_id.clone();
    let tile = item(
        &app,
        entity,
        "assets",
        &format!("asset:{asset}"),
        "asset-entry",
    );
    let at = hierarchy::center(&app, entity, tile);
    click_at(&mut app, at);
    assert_eq!(focused(&app), Some(filter));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
