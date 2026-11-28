//! The editor shell's inspector over package components: the component
//! picker's list, long with the packages' components, and the 2D renderer's
//! fieldless Y Sort.

use crate::editor_driver::{fixture, host_frame, run_until_idle};
use acacia_app::App;
use acacia_editor::presentation::{
    asset_structure::AssetStructurePanel,
    inspector::{InspectorPanel, InspectorRow},
};
use acacia_editor_host::session_thread::SessionThread;
use acacia_ui_api::UiElementId;
use acacia_ui_mount::{UiDocumentStore, UiSelectionKey};
use acacia_window::PRIMARY_WINDOW_ID;

fn pointer_frame(app: &mut App, position: [f32; 2], pressed: bool) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(
        PRIMARY_WINDOW_ID,
        position,
        if pressed { &["LeftButton"] } else { &[] },
    );
    host_frame(app);
}

fn click_at(app: &mut App, position: [f32; 2]) {
    pointer_frame(app, position, true);
    pointer_frame(app, position, false);
    run_until_idle(app);
}

fn secondary(app: &mut App, point: [f32; 2]) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &["RightButton"]);
    app.update();
    pointer_frame(app, point, false);
    run_until_idle(app);
}

fn visible(app: &App, entity: acacia_core::Entity, element: UiElementId) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui_mount::presentation_visible(store.get(entity).unwrap(), element).unwrap()
}

fn named(app: &App, entity: acacia_core::Entity, id: &str) -> UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    store.get(entity).unwrap().element_handle(id).unwrap()
}

fn popup_open(app: &App, entity: acacia_core::Entity, popup: &str) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document.view().is_open_popup(
        document
            .resolve(document.element_handle(popup).unwrap())
            .unwrap(),
    )
}

fn panel(thread: &SessionThread) -> InspectorPanel {
    let snapshot = thread.handle().read().snapshot;
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
}

fn element(app: &App, entity: acacia_core::Entity, row: &InspectorRow, local: &str) -> UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            document.element_handle("inspector-fields").unwrap(),
            &UiSelectionKey::Text(row.key.clone()),
            local,
        )
        .unwrap()
}

fn scroll(app: &mut App, entity: acacia_core::Entity, offset: f32) {
    let view = app
        .world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle("inspector-fields")
        .unwrap();
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .set_scroll_offset(view, [0.0, offset]);
    for _ in 0..8 {
        app.update();
    }
}

fn center(app: &App, entity: acacia_core::Entity, element: UiElementId) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

fn menu_point(app: &App, entity: acacia_core::Entity, popup: &str, item: Option<&str>) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document.element_handle(popup).unwrap();
    let element = item
        .map(|key| {
            document
                .collection_item_handle(element, &UiSelectionKey::Text(key.into()), "menu-command")
                .unwrap()
        })
        .unwrap_or(element);
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

/// The inspector row of `kind`, scrolled into view.
fn shown_row(
    app: &mut App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    kind: &str,
) -> InspectorRow {
    let rows = panel(thread).rows;
    let index = rows.iter().position(|row| row.editor_kind == kind).unwrap();
    scroll(app, entity, index as f32 * 26.0);
    rows[index].clone()
}

fn node(thread: &SessionThread) -> String {
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            session.snapshot().selected_node_id
        })
        .unwrap()
}

fn open_picker(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity) {
    let actions = shown_row(app, thread, entity, "inspector-actions");
    let add = element(app, entity, &actions, "inspector-add");
    let point = center(app, entity, add);
    click_at(app, point);
    assert!(popup_open(app, entity, "component-picker-popup"));
}

/// The picker opens at the top of its list every time, as Slint builds the
/// popup's content anew on each show.
#[test]
fn component_picker_reopens_at_the_top_of_its_list() {
    let (mut app, thread, entity) = fixture();
    node(&thread);
    run_until_idle(&mut app);
    open_picker(&mut app, &thread, entity);
    let options = named(&app, entity, "component-options");
    let offset = |app: &App| {
        app.world
            .resource::<acacia_ui::script::UiPresentationSnapshot>()
            .element(options)
            .unwrap()
            .scroll_y
    };
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .set_scroll_offset(options, [0.0, 76.0]);
    run_until_idle(&mut app);
    assert!(offset(&app) > 0.0, "the list must scroll: {}", offset(&app));
    let close = menu_point(&app, entity, "component-cancel", None);
    click_at(&mut app, close);
    assert!(!popup_open(&app, entity, "component-picker-popup"));
    open_picker(&mut app, &thread, entity);
    assert_eq!(offset(&app), 0.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A component without fields shows its section header alone: Y Sort's header
/// still folds and raises its remove menu, and no empty row follows it.
#[test]
fn a_fieldless_component_shows_its_header_alone() {
    let (mut app, thread, entity) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            let (result, _) = session.create_node_with_preset(
                "Sorted",
                &["YSort"],
                acacia_editor::state::NodeDimension::D2,
            );
            assert!(result.is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    let header = |thread: &SessionThread| {
        let rows = panel(thread).rows;
        let kinds: Vec<&str> = rows
            .iter()
            .filter(|row| row.component == "YSort")
            .map(|row| row.editor_kind.as_str())
            .collect();
        assert_eq!(kinds, ["section-header"], "the Y Sort section's rows");
        let index = rows
            .iter()
            .position(|row| row.component == "YSort")
            .unwrap();
        (index, rows[index].clone())
    };
    let (index, row) = header(&thread);
    assert_eq!(row.group, "Y Sort");
    scroll(&mut app, entity, index as f32 * 26.0);
    let title = element(&app, entity, &row, "field-fold");
    assert!(visible(&app, entity, title));
    let point = center(&app, entity, title);
    click_at(&mut app, point);
    assert!(header(&thread).1.collapsed, "the title folds the section");
    click_at(&mut app, point);
    assert!(!header(&thread).1.collapsed, "a second press unfolds it");
    secondary(&mut app, point);
    let remove = menu_point(
        &app,
        entity,
        "inspector-component-menu",
        Some("inspector-remove-component"),
    );
    click_at(&mut app, remove);
    assert!(
        !panel(&thread)
            .rows
            .iter()
            .any(|row| row.component == "YSort")
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
