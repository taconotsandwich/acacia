//! Where a press leaves keyboard focus. Dock tabs own their pane's focus.
//! Slint's split handles,
//! hierarchy rows, log rows, timeline playhead, asset preview and asset
//! tiles take a press in a touch area of their own, so the press reaches no
//! focus scope: focus stays where it was.

use super::*;
use acacia_ui_api::UiElementId;

pub(super) fn focused(app: &App) -> Option<UiElementId> {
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
pub(super) fn focus_the_filter(app: &mut App, entity: acacia_core::Entity) -> UiElementId {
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
fn a_dock_tab_takes_focus_while_split_handles_and_hierarchy_rows_preserve_it() {
    let (mut app, thread, entity) = fixture();
    let (_, second) = hierarchy::roots(&thread);
    run_until_idle(&mut app);
    focus_the_filter(&mut app, entity);

    let tab = item(&app, entity, "dock-tabs", "log", "dock-tab");
    let at = hierarchy::center(&app, entity, tab);
    click_at(&mut app, at);
    assert_eq!(focused(&app), Some(tab), "a dock tab owns keyboard focus");
    let filter = focus_the_filter(&mut app, entity);

    let handle = item(&app, entity, "dock-splitters", "0", "dock-splitter");
    let at = hierarchy::center(&app, entity, handle);
    click_at(&mut app, at);
    assert_eq!(focused(&app), Some(filter), "a split handle takes no focus");

    // The row of the node the inspector shows already: a row that changed
    // the inspector's target would park the filter's focus as Slint does
    // (`inspector/park.rs`), which is not what this press is about.
    let row = item(&app, entity, "hierarchy", &second, "hierarchy-row");
    let at = hierarchy::center(&app, entity, row);
    click_at(&mut app, at);
    assert_eq!(thread.handle().read().snapshot.selected_node_id, second);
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
    run_until_idle(&mut app);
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

/// The center of the body of the timeline's first clip.
fn clip_body(app: &App, thread: &SessionThread, entity: acacia_core::Entity) -> [f32; 2] {
    let view = thread
        .handle()
        .read()
        .snapshot
        .timeline_panel
        .clone()
        .unwrap();
    let clip = &view.clips[0];
    let key = format!("{}:{}{}", clip.track_id.len(), clip.track_id, clip.id);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let body = document
        .collection_item_handle(
            document.element_handle("timeline-clips").unwrap(),
            &acacia_ui::UiSelectionKey::Text(key),
            "timeline-clip-body",
        )
        .unwrap();
    let rect = acacia_ui::presentation_element_rect(&app.world, document, body).unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

/// Each toast's words and whether it is an error.
fn toast_words(app: &App, entity: acacia_core::Entity) -> Vec<(String, bool)> {
    notifications::toasts(app, entity)
        .into_iter()
        .map(|(words, error, _)| (words, error))
        .collect()
}

/// After a refused inspector edit, a press on a timeline clip leaves focus in
/// the field, as Slint's clip TouchArea does, and adds no toast: a press that
/// moves nothing is no failure, so it has nothing to report. A press on the
/// panel itself takes focus from the field, and the Edit menu's Undo is the
/// project's again.
#[test]
fn a_press_on_a_timeline_clip_after_a_refused_edit_adds_no_toast() {
    let (_temp, mut app, thread, entity, source) = timeline::project_fixture();
    for id in ["timeline-add-track", "timeline-add-clip"] {
        let at = menus::point(&app, entity, id, None);
        click_at(&mut app, at);
    }
    let added = std::fs::read(&source).unwrap();
    let field = field_focus::click_field(&mut app, &thread, entity, "duration", "field-value");
    field_focus::retype(&mut app, "abc");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    let refused = toast_words(&app, entity);
    assert!(
        matches!(refused.as_slice(), [(words, true)] if words.contains("duration")),
        "{refused:?}"
    );

    let clip = clip_body(&app, &thread, entity);
    click_at(&mut app, clip);
    assert_eq!(focused(&app), Some(field), "a clip takes no focus");
    assert_eq!(
        toast_words(&app, entity),
        refused,
        "a press that moved nothing adds no toast"
    );
    assert_eq!(std::fs::read(&source).unwrap(), added);

    let panel = menus::point(&app, entity, "timeline-panel", None);
    click_at(&mut app, panel);
    assert_ne!(focused(&app), Some(field), "the panel takes focus");
    menus::open(&mut app, entity, "menu-edit");
    let undo = menus::point(&app, entity, "menu-edit", Some("undo"));
    click_at(&mut app, undo);
    let view = thread
        .handle()
        .read()
        .snapshot
        .timeline_panel
        .clone()
        .unwrap();
    assert!(view.clips.is_empty(), "Undo takes the clip back");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's channel input starts 14 px in, past its axis label, and nothing
/// handles a press on the label: a press or a drag on it leaves focus where
/// it was.
#[test]
fn a_press_or_drag_on_a_channel_axis_label_leaves_focus_where_it_was() {
    let (mut app, thread, entity) = fixture();
    assert!(
        thread
            .handle()
            .command(|session| session.new_world(None))
            .unwrap()
            .is_success()
    );
    assert!(
        thread
            .handle()
            .command(|session| session.create_node())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut app);
    let filter = focus_the_filter(&mut app, entity);
    let row = fields::panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == "position")
        .unwrap();
    let label = fields::element(&app, entity, &row, "field-axis-0");
    let at = hierarchy::center(&app, entity, label);
    pointer_frame(&mut app, at, true);
    let to = [at[0] + 60.0, at[1]];
    pointer_frame(&mut app, to, true);
    pointer_frame(&mut app, to, false);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(&mut app);
    assert_eq!(focused(&app), Some(filter), "an axis label takes no press");

    let input = fields::element(&app, entity, &row, "field-channel-0");
    let at = hierarchy::center(&app, entity, input);
    click_at(&mut app, at);
    assert_eq!(
        focused(&app),
        Some(input),
        "the channel input takes a press"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
